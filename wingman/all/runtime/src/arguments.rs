//! Bounded named arguments for document tools. Native command IDs, availability
//! and the actual effects of dispatch are always chosen by the host.
use crate::Tool;
use serde_json::{Value, json};

pub(crate) fn finite(value: &Value) -> bool {
    value.as_f64().is_some_and(f64::is_finite)
}

/// Charge an empty-array response envelope plus serialized rows and their separators.
pub fn page_fits(envelope: &Value, row_bytes: usize, rows: usize, limit: usize) -> bool {
    envelope.to_string().len().saturating_add(row_bytes).saturating_add(rows.saturating_sub(1)) <= limit
}

/// Version token for a paged tool's approved snapshot.
pub fn snapshot_revision(value: &impl serde::Serialize) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    struct Hash(Sha256);
    impl std::io::Write for Hash {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hash = Hash(Sha256::new());
    serde_json::to_writer(&mut hash, value).map_err(|e| e.to_string())?;
    let mut token = String::with_capacity(64);
    for byte in hash.0.finalize() {
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

/// Describe a closed object with the given named fields.
pub fn schema(fields: &[(&str, Value)], required: &[&str]) -> Value {
    object(Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()), required)
}

/// Schema for a nonnegative ID or offset.
pub fn integer() -> Value {
    json!({"type":"integer","minimum":0})
}

/// Schema for a short user-visible name.
pub fn title() -> Value {
    json!({"type":"string","minLength":1,"maxLength":255})
}

/// Read a required ID; never substitute an implicit selection on failure.
pub fn id(v: &Value, key: &str) -> Result<u64, String> {
    v[key].as_u64().ok_or_else(|| format!("Expected a nonnegative integer for {key}"))
}

pub fn name_arg(v: &Value) -> Result<&str, String> {
    v["name"].as_str().filter(|s| !s.trim().is_empty() && s.chars().count() <= 255).ok_or_else(|| "Expected a name of 1–255 characters".into())
}

/// Only an absent offset defaults to zero; reject malformed or unrepresentable values.
pub fn offset(v: &Value) -> Result<usize, String> {
    if v.get("offset").is_none() {
        return Ok(0);
    }
    usize::try_from(id(v, "offset")?).map_err(|_| "Offset out of range".into())
}

/// Truncate a returned name without splitting a Unicode character.
pub fn short(s: &str) -> String {
    s.chars().take(255).collect()
}

/// One entry in a host-authored tool allowlist. Its schema is used both to
/// advertise the tool and to check its arguments before native dispatch.
pub struct Action {
    name: &'static str,
    command: &'static str,
    section: &'static str,
    description: &'static str,
    schema: Value,
}

/// An empty native command marks a read-only tool handled directly by the host.
pub fn action(
    name: &'static str,
    command: &'static str,
    section: &'static str,
    description: &'static str,
    properties: Value,
    required: &[&str],
) -> Action {
    Action { name, command, section, description, schema: object(properties, required) }
}

impl Action {
    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn command(&self) -> &'static str {
        self.command
    }

    pub fn into_tool(self) -> Tool {
        Tool::new(self.name, self.description, self.schema, !self.command.is_empty()).section(self.section)
    }

    /// Resolve only a declared tool name. Object contents in array items and
    /// command-specific constraints are checked by the native host, not here.
    pub fn resolve(actions: impl IntoIterator<Item = Self>, name: &str, args: &Value) -> Result<Self, String> {
        let mut matches = actions.into_iter().filter(|spec| spec.name == name);
        let action = matches.next().ok_or("Unknown Wingman tool")?;
        if matches.next().is_some() {
            return Err("Conflicting host tool name.".into());
        }
        let obj = args.as_object().ok_or("Expected a JSON object")?;
        for key in action.schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !obj.contains_key(key) {
                return Err(format!("Missing {key}"));
            }
        }
        for (key, value) in obj {
            let prop = action.schema["properties"].get(key).ok_or_else(|| format!("Unknown parameter {key}"))?;
            if !accepts(prop, value) {
                return Err(format!("Invalid {key}: expected {prop}"));
            }
        }
        Ok(action)
    }
}

fn accepts(prop: &Value, value: &Value) -> bool {
    let valid = match prop["type"].as_str() {
        Some("object") => value.is_object() && value.to_string().len() <= 65536,
        Some("integer") => value.is_i64() || value.is_u64(),
        Some("number") => finite(value),
        Some("string") => value.as_str().is_some_and(|s| {
            s.len() <= 65536
                && (prop["minLength"].as_u64().unwrap_or(0)..=prop["maxLength"].as_u64().unwrap_or(u64::MAX)).contains(&(s.chars().count() as u64))
        }),
        Some("boolean") => value.is_boolean(),
        Some("array") => value.as_array().is_some_and(|a| {
            a.len() as u64 >= prop["minItems"].as_u64().unwrap_or(0)
                && a.len() as u64 <= prop["maxItems"].as_u64().unwrap_or(256)
                && a.iter().all(|v| match prop["items"]["type"].as_str() {
                    Some("integer") => v.is_u64(),
                    Some("number") => finite(v),
                    Some("object") => v.is_object(),
                    _ => false,
                })
        }),
        _ => false,
    };
    valid
        && !prop["enum"].as_array().is_some_and(|values| !values.contains(value))
        && !value.as_f64().is_some_and(|v| prop["minimum"].as_f64().is_some_and(|min| v < min) || prop["maximum"].as_f64().is_some_and(|max| v > max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_budget_includes_the_wrapper_and_array_separators() {
        let rows = vec![json!({"text":"界\"\\".repeat(100)}); 6];
        let row_bytes = rows.iter().map(|row| row.to_string().len()).sum();
        let envelope = json!({"comments":[],"continue":{"start":6}});
        let complete = json!({"comments":rows,"continue":{"start":6}}).to_string().len();
        assert!(page_fits(&envelope, row_bytes, rows.len(), complete));
        assert!(!page_fits(&envelope, row_bytes, rows.len(), complete - 1));
        let huge: Value = serde_json::from_str("1e400").unwrap();
        assert!(!accepts(&json!({"type":"number"}), &huge));
        assert!(!accepts(&json!({"type":"array","items":{"type":"number"}}), &json!([huge])));
    }

    #[test]
    fn resolution_requires_an_unambiguous_tool_and_bounded_named_arguments() {
        let entry = || {
            action(
                "arrange",
                "selection.arrange",
                "Edit",
                "",
                json!({
                    "ids":{"type":"array","items":{"type":"integer","minimum":0},"minItems":1,"maxItems":2},
                    "mode":{"type":"string","enum":["left","right"]}, "space":{"type":"number","minimum":0}
                }),
                &["ids", "mode"],
            )
        };
        let valid = json!({"ids":[1,2],"mode":"left","space":0.5});
        assert!(Action::resolve([entry()], "arrange", &valid).is_ok());
        assert!(Action::resolve([entry(), entry()], "arrange", &valid).is_err());
        for invalid in [
            json!({"ids":[1]}),
            json!({"ids":[1],"mode":"other"}),
            json!({"ids":[-1],"mode":"left"}),
            json!({"ids":[1,2,3],"mode":"left"}),
            json!({"ids":[1],"mode":"left","space":-1}),
            json!({"ids":[1],"mode":"left","extra":true}),
        ] {
            assert!(Action::resolve([entry()], "arrange", &invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_malformed_offset_never_defaults_to_the_first_page() {
        assert_eq!(offset(&json!({})), Ok(0));
        for value in [Value::Null, json!(-2), json!("0"), json!(0.5)] {
            assert!(offset(&json!({"offset":value})).is_err());
        }
    }

    #[test]
    fn string_bounds_count_characters_not_utf8_bytes() {
        assert!(!accepts(&title(), &json!("")));
        assert!(accepts(&title(), &json!("界".repeat(255))));
        assert!(!accepts(&title(), &json!("a".repeat(256))));
    }
}
