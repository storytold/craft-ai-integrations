//! Conversations in `text.complete`: how an app sends back what the model said before and what its
//! tools answered, so an assistant can work in steps on any route.
//!
//! A conversation is the request's `inputs`, in the order it happened. What the person wrote is a
//! `prompt` input, as in a request with no history. Two more inputs carry the rest:
//! - `assistant`: an [`AssistantTurn`], what the model said and which tools it asked for;
//! - `tool-result`: a [`ToolResult`], what one of those tools answered.
//!
//! Both are inputs, not a field of their own, so everything that already walks the inputs sees
//! them: the check against the model, the consent screen, the run record. A model whose spec does
//! not list them refuses them before anything is sent.
//!
//! ```
//! use craft_ai_core::chat::{self, AssistantTurn, ToolCall, ToolResult};
//! use craft_ai_core::{CapabilityId, InputRole, Payload, Request};
//!
//! let asked = AssistantTurn::new("", vec![ToolCall::new("c1", "read_document", "{}")]);
//! let request = Request::new(CapabilityId::parse(chat::CAPABILITY)?)
//!     .with_input(InputRole::Prompt, Payload::text("Add a title."));
//! let request = chat::with_assistant(request, &asked)?;
//! let request = chat::with_tool_result(request, &ToolResult::new("c1", "One paragraph."))?;
//! assert_eq!(request.inputs.len(), 3);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`Request::validate`] checks the order: the person speaks first, every tool call is answered
//! once before anything else is said, and the last word is the person's or a tool's. Providers
//! refuse a conversation that breaks this, each in its own words.
//!
//! Everything a model returned is untrusted. [`ToolCall::arguments`] is the model's own text and
//! may not be valid JSON, so an app checks it before it runs a tool.

use std::collections::HashSet;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{AiError, ErrorKind};
use crate::job::Event;
use crate::model::InputRole;
use crate::payload::{Limits, Payload};
use crate::request::Request;

/// The capability id this module describes.
pub const CAPABILITY: &str = "text.complete";
/// The media type of both inputs. Consent counts it as text, which is what it holds.
pub const MEDIA_TYPE: &str = "application/json";
/// Most tools one reply may ask for.
pub const MAX_TOOL_CALLS: usize = 64;
/// Longest id of a tool call, in bytes.
pub const MAX_CALL_ID_BYTES: usize = 256;

/// One tool the model asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Names this call, so its [`ToolResult`] can say which one it answers.
    pub id: String,
    pub name: String,
    /// The model's own text. Meant to be a JSON object, not checked to be one.
    pub arguments: String,
}

impl ToolCall {
    /// A call as an app or an adapter builds it.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        arguments: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            arguments: arguments.into(),
        }
    }
}

/// What the model said in an earlier reply. More fields may come, so build it with
/// [`new`](Self::new) or [`from_events`](Self::from_events).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssistantTurn {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
}

impl AssistantTurn {
    /// A reply with this text and these tool calls, either of which may be empty, but not both.
    pub fn new(text: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            text: text.into(),
            tool_calls,
        }
    }

    /// The reply a finished job's events add up to, or `None` when it said nothing and asked for
    /// nothing. Pass every event of the job, in order. A structured answer counts as text.
    pub fn from_events(events: &[Event]) -> Option<Self> {
        let mut turn = Self::default();
        for event in events {
            match event {
                Event::TextDelta { text } => turn.text.push_str(text),
                Event::ToolCall {
                    id,
                    name,
                    arguments,
                } => turn.tool_calls.push(ToolCall::new(
                    id.as_str(),
                    name.as_str(),
                    arguments.as_str(),
                )),
                Event::Output(o) => match &o.payload {
                    Payload::Text { text } => turn.text.push_str(text),
                    Payload::Inline { media_type, data } if media_type.as_str() == MEDIA_TYPE => {
                        turn.text.push_str(&String::from_utf8_lossy(data));
                    }
                    _ => {}
                },
                Event::Notice { .. } => {}
            }
        }
        (!turn.is_empty()).then_some(turn)
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tool_calls.is_empty()
    }
}

/// What a tool answered. A tool that failed says so in `content`. More fields may come, so build
/// it with [`new`](Self::new).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToolResult {
    /// The [`ToolCall::id`] this answers.
    pub call: String,
    pub content: String,
}

impl ToolResult {
    /// The answer to the call with the id `call`.
    pub fn new(call: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            call: call.into(),
            content: content.into(),
        }
    }
}

/// `request` with `turn` as its next input.
pub fn with_assistant(request: Request, turn: &AssistantTurn) -> Result<Request, AiError> {
    Ok(request.with_input(InputRole::Assistant, encode(turn)?))
}

/// `request` with `result` as its next input.
pub fn with_tool_result(request: Request, result: &ToolResult) -> Result<Request, AiError> {
    Ok(request.with_input(InputRole::ToolResult, encode(result)?))
}

fn encode<T: Serialize>(value: &T) -> Result<Payload, AiError> {
    let data = serde_json::to_vec(value)
        .map_err(|_| AiError::new(ErrorKind::Internal, "could not encode the conversation"))?;
    Payload::inline(MEDIA_TYPE, data)
}

/// Reads an `assistant` input. Refused when it is empty, or asks for too many tools, for one with
/// no name, or for two under one id.
pub fn assistant_turn(payload: &Payload) -> Result<AssistantTurn, AiError> {
    let turn: AssistantTurn = decode(payload)?;
    if turn.is_empty() {
        return Err(AiError::invalid("an earlier reply is empty"));
    }
    if turn.tool_calls.len() > MAX_TOOL_CALLS {
        return Err(AiError::invalid(format!(
            "an earlier reply asks for more than {MAX_TOOL_CALLS} tools"
        )));
    }
    let mut ids = HashSet::new();
    for call in &turn.tool_calls {
        if call.name.is_empty() {
            return Err(AiError::invalid("a tool call has no tool name"));
        }
        if !usable_id(&call.id) || !ids.insert(call.id.as_str()) {
            return Err(AiError::invalid(
                "each tool call in a reply needs an id of its own",
            ));
        }
    }
    Ok(turn)
}

/// Reads a `tool-result` input.
pub fn tool_result(payload: &Payload) -> Result<ToolResult, AiError> {
    decode(payload)
}

fn decode<T: DeserializeOwned>(payload: &Payload) -> Result<T, AiError> {
    match payload {
        Payload::Inline { media_type, data } if media_type.as_str() == MEDIA_TYPE => {
            // The cause is left out: serde quotes the value, which is the person's text.
            serde_json::from_slice(data)
                .map_err(|_| AiError::invalid("a conversation input could not be read"))
        }
        _ => Err(AiError::invalid(
            "a conversation input must be inline application/json",
        )),
    }
}

/// The words in a conversation input: what was said, and each tool's arguments or answer. Empty for
/// any other input, and for one that cannot be read. A log cleaner needs them as written, not as
/// the JSON around them escapes them.
pub fn texts(role: &InputRole, payload: &Payload) -> Vec<String> {
    match role {
        InputRole::Assistant => decode::<AssistantTurn>(payload)
            .map(|t| {
                std::iter::once(t.text)
                    .chain(t.tool_calls.into_iter().map(|c| c.arguments))
                    .collect()
            })
            .unwrap_or_default(),
        InputRole::ToolResult => decode::<ToolResult>(payload)
            .map(|r| vec![r.content])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Whether an id can be sent back: not empty, not over [`MAX_CALL_ID_BYTES`], no control
/// characters.
fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_CALL_ID_BYTES && !id.chars().any(char::is_control)
}

/// `calls` with an id of its own on each. Some servers leave ids out or repeat one, and a result
/// could then not say what it answers. A usable id is kept unless an earlier call in the reply has
/// it. `turn` is how many replies the conversation already had, so a made-up id differs from one
/// made up for an earlier reply.
pub fn with_usable_ids(mut calls: Vec<ToolCall>, turn: usize) -> Vec<ToolCall> {
    let mut taken: HashSet<String> = HashSet::new();
    let mut next = 0usize;
    for call in &mut calls {
        while !usable_id(&call.id) || taken.contains(&call.id) {
            call.id = format!("call-{turn}-{next}");
            next = next.saturating_add(1);
        }
        taken.insert(call.id.clone());
    }
    calls
}

/// Checks the order of a conversation (see the module docs). A request with no earlier reply and
/// no tool result is not one, and passes.
pub(crate) fn check(request: &Request, limits: &Limits) -> Result<(), AiError> {
    let of_model = |role: &InputRole| matches!(role, InputRole::Assistant | InputRole::ToolResult);
    if !request.inputs.iter().any(|i| of_model(&i.role)) {
        return Ok(());
    }
    let mut person_spoke = false;
    let mut model_spoke_last = false;
    // Ids of the calls in the newest reply that no result has answered yet.
    let mut waiting: Vec<String> = Vec::new();
    for input in &request.inputs {
        if of_model(&input.role) {
            // These are text, so they get the text limit, not the larger one for inline media.
            let most = u64::try_from(limits.max_text_bytes).unwrap_or(u64::MAX);
            if input.payload.size_hint().is_none_or(|n| n > most) {
                return Err(AiError::invalid(format!(
                    "an earlier reply or tool result is over the limit of {most} bytes"
                )));
            }
        }
        match input.role {
            // Adapters move system text to the front, so it is not part of the order.
            InputRole::System => {}
            InputRole::ToolResult => {
                let result = tool_result(&input.payload)?;
                let Some(at) = waiting.iter().position(|id| *id == result.call) else {
                    return Err(AiError::invalid(
                        "a tool result answers no open tool call of the reply before it",
                    ));
                };
                waiting.swap_remove(at);
                model_spoke_last = false;
            }
            _ if !waiting.is_empty() => return Err(unanswered()),
            InputRole::Assistant => {
                if !person_spoke {
                    return Err(AiError::invalid("a conversation must start with a prompt"));
                }
                let turn = assistant_turn(&input.payload)?;
                waiting = turn.tool_calls.into_iter().map(|c| c.id).collect();
                model_spoke_last = true;
            }
            _ => {
                person_spoke = true;
                model_spoke_last = false;
            }
        }
    }
    if !waiting.is_empty() {
        return Err(unanswered());
    }
    if model_spoke_last {
        return Err(AiError::invalid(
            "a conversation must end with a prompt or a tool result",
        ));
    }
    Ok(())
}

fn unanswered() -> AiError {
    AiError::invalid("every tool call needs its result before the conversation goes on")
}

#[cfg(test)]
mod tests;
