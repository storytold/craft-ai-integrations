pub(super) use crate::project_data::check_size;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn text(value: &Value) -> Result<String, String> {
    if let Some(s) = value.as_str() {
        return Ok(s.to_owned());
    }
    if value.is_null() {
        return Ok(String::new());
    }
    let parts = value.as_array().ok_or("Saved message content is not text.")?;
    let mut out = String::new();
    for part in parts {
        if part["type"] == "text" {
            out.push_str(part["text"].as_str().ok_or("Saved text block has no text.")?);
        } else if part["type"] == "image_url" {
            out.push_str("[Document image not retained; ask for a fresh approved preview if needed.]");
        } else {
            return Err("Unsupported saved content block.".into());
        }
    }
    Ok(out)
}

/// Whitelist conversation fields. System prompts, endpoint details and images aren't document history.
pub(super) fn messages(input: &[Value]) -> Result<Vec<Value>, String> {
    let mut output = Vec::new();
    let mut waiting = BTreeMap::new();
    for message in input {
        let role = message["role"].as_str().ok_or("Saved message has no role.")?;
        if !matches!(role, "user" | "assistant" | "tool") {
            return Err("Saved history cannot contain system or developer instructions.".into());
        }
        if role != "tool" && !waiting.is_empty() {
            return Err("Saved history contains an unfinished tool exchange before another message.".into());
        }
        let mut saved = json!({"role":role,"content":text(&message["content"])?});
        if role == "assistant" && (message["_wingman_separate_reasoning"] == true || message["reasoning_content"].is_string()) {
            saved["_wingman_separate_reasoning"] = true.into();
        }
        if role == "tool" {
            let id = message["tool_call_id"].as_str().ok_or("Saved tool receipt has no call id.")?;
            if waiting.remove(id).is_none() {
                return Err("Saved tool receipt does not match a preceding call.".into());
            }
            saved["tool_call_id"] = id.into();
        } else if role == "assistant"
            && let Some(calls) = message.get("tool_calls")
        {
            let mut kept = Vec::new();
            for call in calls.as_array().ok_or("Saved tool calls are not a list.")? {
                let id = call["id"].as_str().filter(|s| !s.is_empty()).ok_or("Saved tool call has no id.")?;
                if waiting.contains_key(id) {
                    return Err("Saved history repeats a tool call id.".into());
                }
                let name = call["function"]["name"].as_str().ok_or("Saved tool call has no name.")?;
                let arguments = call["function"]["arguments"].as_str().ok_or("Saved tool call has no arguments.")?;
                if !serde_json::from_str::<Value>(arguments).is_ok_and(|v| v.is_object()) {
                    return Err("Saved tool arguments are not a JSON object.".into());
                }
                waiting.insert(id.to_owned(), ());
                kept.push(json!({"id":id,"type":"function","function":{"name":name,"arguments":arguments}}));
            }
            saved["tool_calls"] = kept.into();
        }
        output.push(saved);
    }
    for id in waiting.keys() {
        output.push(json!({"role":"tool","tool_call_id":id,"content":json!({"outcome":"unknown",
            "message":"Request was interrupted. Verify the current state before repeating this action."}).to_string()}));
    }
    Ok(output)
}
