//! A conversation with tool results through the OpenAI-compatible provider: what the next request
//! carries, and that every tool call comes back with an id it can be answered by. A scripted
//! localhost server; no real network and no real key.

mod support;

use std::time::Duration;

use craft_ai_core::chat::{self, AssistantTurn, ToolCall, ToolResult};
use craft_ai_core::conformance::run_lifecycle_paced;
use craft_ai_core::job::JobState;
use craft_ai_core::{
    CapabilityId, ErrorKind, InputRole, ModelId, Payload, Provider, Request, SecretString,
};
use craft_ai_openai::catalog::{self, Kind};
use craft_ai_openai::{OpenAiConfig, OpenAiProvider};
use serde_json::{Value, json};
use support::{Reply, Server, Step, sse};

fn provider(url: &str) -> OpenAiProvider {
    let mut config = OpenAiConfig::new(url).with_key(SecretString::new("sk-test-needle-123"));
    config.send_retry = craft_ai_core::Backoff::NEVER;
    OpenAiProvider::new(config).unwrap()
}

fn model() -> ModelId {
    ModelId::new("gpt-4o").unwrap()
}

/// A request that offers one tool.
fn ask(text: &str) -> Request {
    Request::new(CapabilityId::parse(chat::CAPABILITY).unwrap())
        .with_input(InputRole::Prompt, Payload::text(text))
        .with_param(
            "tools",
            json!([{"type": "function", "function": {"name": "read_document"}}]),
        )
}

/// The reply the finished job adds up to.
fn reply(url: &str, request: &Request) -> AssistantTurn {
    let pause = || std::thread::sleep(Duration::from_millis(5));
    let done = run_lifecycle_paced(&provider(url), &model(), request, &pause).unwrap();
    assert_eq!(done.state, JobState::Succeeded);
    AssistantTurn::from_events(&done.events).unwrap()
}

fn whole(message: &Value) -> Reply {
    Reply::Json(200, json!({"choices": [{"message": message}]}).to_string())
}

/// The full loop: the model asks for a tool, the app answers, the model finishes.
#[test]
fn a_tool_result_goes_back_to_the_model_that_asked() {
    let asks = Server::start(|_| {
        whole(&json!({"content": null, "tool_calls": [
            {"id": "srv-1", "type": "function",
             "function": {"name": "read_document", "arguments": "{\"page\":1}"}}]}))
    });
    let first = ask("Add a title.");
    let turn = reply(&asks.url, &first);
    assert_eq!(
        turn.tool_calls,
        [ToolCall::new("srv-1", "read_document", "{\"page\":1}")]
    );

    let next = chat::with_assistant(first, &turn).unwrap();
    let next = chat::with_tool_result(next, &ToolResult::new("srv-1", "One page.")).unwrap();
    let next = next.with_input(InputRole::System, Payload::text("Be brief."));
    let ends = Server::start(|_| whole(&json!({"content": "Done."})));
    assert_eq!(reply(&ends.url, &next).text, "Done.");
    assert_eq!(
        ends.recorded()[0].body_json()["messages"],
        json!([
            {"role": "system", "content": "Be brief."},
            {"role": "user", "content": "Add a title."},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "srv-1", "type": "function",
                 "function": {"name": "read_document", "arguments": "{\"page\":1}"}}]},
            {"role": "tool", "tool_call_id": "srv-1", "content": "One page."},
        ])
    );
}

/// Ids arrive once, on the first fragment, or on every fragment; both read as one id.
#[test]
fn streamed_tool_calls_keep_the_servers_ids() {
    let server = Server::start(|_| {
        let part =
            |calls: Value| sse(&json!({"choices": [{"delta": {"tool_calls": calls}}]}).to_string());
        Reply::Sse(vec![
            part(
                json!([{"index": 0, "id": "a", "function": {"name": "f", "arguments": "{"}},
                        {"index": 1, "id": "b", "function": {"name": "g", "arguments": "{}"}}]),
            ),
            part(json!([{"index": 0, "id": "a", "function": {"arguments": "}"}}])),
            Step::Send("data: [DONE]\n\n".into()),
        ])
    });
    assert_eq!(
        reply(&server.url, &ask("go").streaming()).tool_calls,
        [ToolCall::new("a", "f", "{}"), ToolCall::new("b", "g", "{}")]
    );
}

/// Some local servers send no id, or the same one twice. Each call still gets its own, and a later
/// reply's ids differ from an earlier one's.
#[test]
fn missing_and_repeated_ids_are_made_usable() {
    let server = Server::start(|_| {
        let call = json!({"function": {"name": "read_document", "arguments": "{}"}});
        let same = json!({"id": "x", "function": {"name": "read_document", "arguments": "{}"}});
        whole(&json!({"content": "", "tool_calls": [call, same, same]}))
    });
    let first = ask("go");
    let turn = reply(&server.url, &first);
    let ids =
        |t: &AssistantTurn| -> Vec<String> { t.tool_calls.iter().map(|c| c.id.clone()).collect() };
    assert_eq!(ids(&turn), ["call-0-0", "x", "call-0-1"]);

    let mut next = chat::with_assistant(first, &turn).unwrap();
    for id in ids(&turn) {
        next = chat::with_tool_result(next, &ToolResult::new(id, "ok")).unwrap();
    }
    assert_eq!(
        ids(&reply(&server.url, &next)),
        ["call-1-0", "x", "call-1-1"]
    );
}

/// Asking for a tool before giving the JSON answer is not a broken answer.
#[test]
fn a_structured_request_may_ask_for_a_tool_first() {
    let request = ask("go").with_param("response_format", json!({"type": "json_object"}));
    let asks = Server::start(|_| {
        whole(&json!({"content": null, "tool_calls": [
            {"id": "a", "function": {"name": "read_document", "arguments": "{}"}}]}))
    });
    assert_eq!(reply(&asks.url, &request).tool_calls.len(), 1);
    let answers = Server::start(|_| whole(&json!({"content": "{\"n\": 1}"})));
    assert_eq!(reply(&answers.url, &request).text, "{\"n\":1}");
}

/// A conversation in the wrong order is refused before anything is sent.
#[test]
fn a_broken_conversation_never_leaves() {
    let server = Server::start(|_| whole(&json!({"content": "no"})));
    let asked = AssistantTurn::new("", vec![ToolCall::new("a", "read_document", "{}")]);
    let unanswered = chat::with_assistant(ask("go"), &asked).unwrap();
    let error = provider(&server.url)
        .submit(&model(), &unanswered)
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
    assert!(server.recorded().is_empty());
}

/// A model declared as plain chat takes earlier replies, but not tool results.
#[test]
fn a_plain_chat_model_takes_replies_but_no_tool_results() {
    let info = catalog::declare("my-model", &[Kind::Chat]).unwrap();
    let spec = info
        .spec_for(&CapabilityId::parse(chat::CAPABILITY).unwrap())
        .unwrap();
    assert!(spec.accepts.contains_key(&InputRole::Assistant));
    assert!(!spec.accepts.contains_key(&InputRole::ToolResult));
}
