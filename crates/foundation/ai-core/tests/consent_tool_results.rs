//! What a tool answered in a conversation needs a yes that named it: a yes to sending text, given
//! before or after, never covers it.
use craft_ai_core::chat::{self, AssistantTurn, ToolCall, ToolResult};
use craft_ai_core::*;

fn prompt() -> Request {
    Request::new(CapabilityId::parse(chat::CAPABILITY).unwrap())
        .with_input(InputRole::Prompt, Payload::text("Add a title."))
}

/// What the next step of a conversation sends, with or without a tool result in it.
fn disclosure(with_result: bool) -> Disclosure {
    let calls = if with_result {
        vec![ToolCall::new("c1", "read_document", "{}")]
    } else {
        Vec::new()
    };
    let mut request =
        chat::with_assistant(prompt(), &AssistantTurn::new("Looking.", calls)).unwrap();
    if with_result {
        let result = ToolResult::new("c1", "the whole document");
        request = chat::with_tool_result(request, &result).unwrap();
    }
    let connection: Connection = serde_json::from_value(serde_json::json!({
        "id": "hosted", "label": "Hosted", "provider": "openai-compatible",
        "endpoint": "https://api.example.com/v1", "locality": "remote",
        "auth": {"kind": "none"}, "billing": "metered", "models": [],
    }))
    .unwrap();
    Disclosure::for_request(&AppId::new("wordcraft").unwrap(), &connection, &request)
}

#[test]
fn a_yes_to_text_does_not_cover_tool_results() {
    let mut ledger = ConsentLedger::default();
    ledger.grant(&disclosure(false));
    assert!(!ledger.needs_consent(&disclosure(false), 0));
    assert!(ledger.needs_consent(&disclosure(true), 0));

    // The yes that names them is enough for the whole conversation, with or without one.
    ledger.grant(&disclosure(true));
    assert!(!ledger.needs_consent(&disclosure(true), 0));
    assert!(!ledger.needs_consent(&disclosure(false), 0));
}

/// Each yes keeps its own end, whichever came first.
#[test]
fn a_later_yes_to_text_does_not_lengthen_the_one_for_tool_results() {
    let mut ledger = ConsentLedger::default();
    ledger.grant_until(&disclosure(true), 100);
    ledger.grant(&disclosure(false));
    assert!(!ledger.needs_consent(&disclosure(true), 99));
    assert!(ledger.needs_consent(&disclosure(true), 100));
    assert!(!ledger.needs_consent(&disclosure(false), 100));
}

#[test]
fn a_record_saved_before_this_was_asked_does_not_cover_tool_results() {
    let mut ledger = ConsentLedger::default();
    ledger.grant(&disclosure(false));
    let old = serde_json::to_string(&ledger).unwrap();
    assert!(!old.contains("tool_results"), "{old}");
    let read: ConsentLedger = serde_json::from_str(&old).unwrap();
    assert!(read.needs_consent(&disclosure(true), 0));

    ledger.grant(&disclosure(true));
    let saved = serde_json::to_string(&ledger).unwrap();
    let read: ConsentLedger = serde_json::from_str(&saved).unwrap();
    assert!(!read.needs_consent(&disclosure(true), 0));
}
