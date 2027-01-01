//! The order a conversation must keep, what is read from untrusted turns, and made-up call ids.

use super::*;
use crate::capability::CapabilityId;
use crate::job::Output;
use crate::model::CapabilitySpec;
use crate::payload::PayloadKind;

fn spec() -> CapabilitySpec {
    CapabilitySpec::new(CapabilityId::parse(CAPABILITY).unwrap())
        .accepting(InputRole::Prompt, 9)
        .accepting(InputRole::System, 1)
        .accepting(InputRole::Assistant, 9)
        .accepting(InputRole::ToolResult, 9)
}

fn empty() -> Request {
    Request::new(CapabilityId::parse(CAPABILITY).unwrap())
}

fn says(r: Request, text: &str) -> Request {
    r.with_input(InputRole::Prompt, Payload::text(text))
}

/// A reply that asks for one tool per id.
fn asks(r: Request, ids: &[&str]) -> Request {
    let calls = ids.iter().map(|id| ToolCall::new(*id, "f", "{}")).collect();
    with_assistant(r, &AssistantTurn::new("", calls)).unwrap()
}

fn answers(r: Request, id: &str) -> Request {
    with_tool_result(r, &ToolResult::new(id, "ok")).unwrap()
}

fn checked(r: &Request) -> Result<(), String> {
    r.validate(&spec(), &Limits::default())
        .map_err(|e| e.message)
}

#[test]
fn a_conversation_in_order_passes() {
    let plain = says(says(empty(), "a"), "b");
    assert_eq!(checked(&plain), Ok(()));
    let tools = answers(answers(asks(says(empty(), "a"), &["1", "2"]), "2"), "1");
    assert_eq!(checked(&tools), Ok(()));
    // The same id in a later reply is a new call, and system text may sit anywhere.
    let more = asks(tools, &["1"]).with_input(InputRole::System, Payload::text("s"));
    assert_eq!(checked(&says(answers(more, "1"), "thanks")), Ok(()));
}

#[test]
fn a_conversation_out_of_order_is_refused() {
    let asked = asks(says(empty(), "a"), &["1", "2"]);
    let half = answers(asked.clone(), "1");
    let said = AssistantTurn::new("hello", Vec::new());
    for (bad, why) in [
        (says(asks(empty(), &["1"]), "a"), "start with a prompt"),
        (asked, "needs its result"),
        (says(half.clone(), "b"), "needs its result"),
        (asks(half.clone(), &["3"]), "needs its result"),
        // Answering late, or only the newer call, does not repair a skipped one.
        (answers(says(half.clone(), "b"), "2"), "needs its result"),
        (answers(asks(half.clone(), &["3"]), "3"), "needs its result"),
        (answers(half.clone(), "1"), "answers no open tool call"),
        (answers(half, "9"), "answers no open tool call"),
        (
            answers(says(empty(), "a"), "1"),
            "answers no open tool call",
        ),
        (
            with_assistant(says(empty(), "a"), &said).unwrap(),
            "must end with",
        ),
    ] {
        let error = checked(&bad).unwrap_err();
        assert!(error.contains(why), "{error} should say {why}");
    }
}

#[test]
fn a_model_that_lists_no_turns_refuses_them() {
    let one_shot = CapabilitySpec::new(CapabilityId::parse(CAPABILITY).unwrap())
        .accepting(InputRole::Prompt, 9);
    let talk = answers(asks(says(empty(), "a"), &["1"]), "1");
    assert!(talk.validate(&one_shot, &Limits::default()).is_err());
}

#[test]
fn an_unusable_reply_is_refused_without_quoting_it() {
    let turn = |v: &str| assistant_turn(&Payload::inline(MEDIA_TYPE, v.as_bytes().to_vec())?);
    for bad in [
        r#"{"text":""}"#,
        r#"{"tool_calls":[{"id":"1","name":"","arguments":"{}"}]}"#,
        r#"{"tool_calls":[{"id":"","name":"f","arguments":"{}"}]}"#,
        r#"{"tool_calls":[{"id":"a\nb","name":"f","arguments":"{}"}]}"#,
        r#"{"tool_calls":[{"id":"1","name":"f","arguments":"{}"},{"id":"1","name":"g","arguments":"{}"}]}"#,
        r#"{"text":{"private":"words"}}"#,
        r#"{"tool_calls":"private"}"#,
    ] {
        let error = turn(bad).unwrap_err();
        assert!(!error.message.contains("private"), "{}", error.message);
    }
    let many = (0..=MAX_TOOL_CALLS)
        .map(|n| ToolCall::new(n.to_string(), "f", "{}"))
        .collect();
    let many = encode(&AssistantTurn::new("", many)).unwrap();
    assert!(assistant_turn(&many).is_err());
    assert!(assistant_turn(&Payload::text("{\"text\":\"hi\"}")).is_err());
    let png = Payload::inline("image/png", b"{\"text\":\"hi\"}".to_vec()).unwrap();
    assert!(assistant_turn(&png).is_err());
    // A field added later does not stop an older build reading the turn.
    assert_eq!(turn(r#"{"text":"hi","new":1}"#).unwrap().text, "hi");
}

#[test]
fn turns_keep_the_text_limit() {
    let limits = Limits {
        max_text_bytes: 128,
        ..Limits::default()
    };
    let asked = |text: &str| {
        let calls = vec![ToolCall::new("1", "f", "{}")];
        with_assistant(says(empty(), "a"), &AssistantTurn::new(text, calls)).unwrap()
    };
    let check = |said: &str, result: &str| {
        with_tool_result(asked(said), &ToolResult::new("1", result))
            .unwrap()
            .validate(&spec(), &limits)
            .map_err(|e| e.message)
    };
    // The short pair passes, so each refusal below is about the one turn that is too long.
    assert_eq!(check("hi", "ok"), Ok(()));
    let long = "x".repeat(129);
    for error in [check(&long, "ok"), check("hi", &long)] {
        let error = error.unwrap_err();
        assert!(error.contains("over the limit"), "{error}");
    }
}

#[test]
fn a_finished_job_becomes_the_next_turn() {
    let text = |t: &str| Event::TextDelta { text: t.into() };
    let call = Event::ToolCall {
        id: "1".into(),
        name: "f".into(),
        arguments: "{}".into(),
    };
    let turn = AssistantTurn::from_events(&[text("a"), text("b"), call]).unwrap();
    assert_eq!(
        turn,
        AssistantTurn::new("ab", vec![ToolCall::new("1", "f", "{}")])
    );
    let structured = Event::Output(Output {
        payload: Payload::inline(MEDIA_TYPE, b"{}".to_vec()).unwrap(),
        label: None,
    });
    assert_eq!(
        AssistantTurn::from_events(&[structured]).unwrap().text,
        "{}"
    );
    assert_eq!(AssistantTurn::from_events(&[]), None);
}

#[test]
fn made_up_ids_are_unique_and_good_ones_are_kept() {
    let calls = ["", "x", "x", "call-3-0", "bad\n"].map(|id| ToolCall::new(id, "f", "{}"));
    let ids: Vec<String> = with_usable_ids(calls.to_vec(), 3)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["call-3-0", "x", "call-3-1", "call-3-2", "call-3-3"]);
}

/// An event saved before calls had ids still reads, and its turn is refused rather than sent.
#[test]
fn an_event_without_an_id_still_reads() {
    let old = r#"{"type":"tool_call","name":"f","arguments":"{}"}"#;
    let event: Event = serde_json::from_str(old).unwrap();
    let turn = AssistantTurn::from_events(&[event]).unwrap();
    assert!(assistant_turn(&encode(&turn).unwrap()).is_err());
}

/// Consent already given for text covers a turn, and the consent screen shows its size.
#[test]
fn a_turn_counts_as_text() {
    let talk = answers(asks(says(empty(), "a"), &["1"]), "1");
    for input in &talk.inputs {
        assert_eq!(input.payload.kind(), PayloadKind::Text);
        assert!(input.payload.size_hint().is_some());
    }
}
