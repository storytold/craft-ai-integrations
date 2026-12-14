//! Bounded, inert project metadata, available without a panel or agent transport.
use serde_json::Value;
mod json;

/// Match the native JSON reader's recursion limit without allocating another document.
pub fn check_json(bytes: &[u8]) -> Result<(), String> {
    json::validate(bytes)
}

pub const KEY: &str = "wingman.conversations";

/// Keep legacy project metadata across undo/redo without modifying other extensions.
/// The host owns copy-on-write and revision tracking; this only changes our key.
pub fn set_extension<T>(extensions: &mut std::collections::BTreeMap<String, std::sync::Arc<T>>, value: &Option<std::sync::Arc<T>>) {
    if let Some(data) = value {
        extensions.insert(KEY.into(), data.clone());
    } else {
        extensions.remove(KEY);
    }
}
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Move opaque uses of our reserved transport name aside without overwriting any value.
/// A subsequent import recognizes only the new canonical payload; retained values stay inert.
pub fn preserve_reserved_names<'a>(reserved: &str, names: impl IntoIterator<Item = &'a mut String>) {
    let names: Vec<_> = names.into_iter().collect();
    let mut occupied: std::collections::BTreeSet<_> = names.iter().map(|name| name.to_ascii_lowercase()).collect();
    let mut next = 0usize;
    for name in names {
        if !name.eq_ignore_ascii_case(reserved) {
            continue;
        }
        loop {
            next += 1;
            let candidate = format!("{reserved}.retained.{next}");
            if occupied.insert(candidate.to_ascii_lowercase()) {
                *name = candidate;
                break;
            }
        }
    }
}

pub fn check_size(value: &Value) -> Result<(), String> {
    fn visit(value: &Value, depth: usize, bytes: &mut usize) -> Result<(), String> {
        if depth > 64 {
            return Err("Saved conversations are nested too deeply.".into());
        }
        *bytes = bytes.saturating_add(8);
        if let Value::String(s) = value {
            *bytes = bytes.saturating_add(s.len());
        }
        if *bytes > MAX_BYTES {
            return Err("Saved conversations exceed 16 MiB. Remove earlier threads to save more.".into());
        }
        match value {
            Value::Array(items) => {
                for value in items {
                    visit(value, depth + 1, bytes)?;
                }
            }
            Value::Object(fields) => {
                for (key, value) in fields {
                    *bytes = bytes.saturating_add(key.len());
                    visit(value, depth + 1, bytes)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    visit(value, 0, &mut 0)?;
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .filter(|n| *n <= MAX_BYTES)
                .ok_or_else(|| std::io::Error::other("Saved conversations exceed 16 MiB."))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Counter(0), value).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opaque_reserved_values_keep_unique_inert_names() {
        let mut names = ["payload".to_owned(), "PAYLOAD".to_owned(), "payload.retained.1".to_owned(), "other".to_owned()];
        preserve_reserved_names("payload", names.iter_mut());
        assert_eq!(names, ["payload.retained.2", "payload.retained.3", "payload.retained.1", "other"]);
    }

    #[test]
    fn native_json_validation_enforces_the_readers_nesting_budget() {
        let mut value = json!({"draft":"safe"});
        assert!(check_json(&serde_json::to_vec(&value).unwrap()).is_ok());
        for _ in 0..130 {
            value = Value::Array(vec![value]);
        }
        assert!(check_json(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    #[test]
    fn saved_metadata_limits_include_escaped_bytes_and_container_depth() {
        assert!(check_size(&json!({"draft":"A\nsmall draft", "archives":[]})).is_ok());
        let escaped = Value::String("\0".repeat(MAX_BYTES / 4));
        assert!(check_size(&escaped).is_err());
        let mut nested = Value::Null;
        for _ in 0..65 {
            nested = Value::Array(vec![nested]);
        }
        assert!(check_size(&nested).is_err());
    }
}
