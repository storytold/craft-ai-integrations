//! Bounded, inert project metadata, available without a panel or agent transport.
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};
mod json;

/// Match the native JSON reader's recursion limit without allocating another document.
pub fn check_json(bytes: &[u8]) -> Result<(), String> {
    json::validate(bytes)
}

pub const KEY: &str = "wingman.conversations";

/// Keep legacy project metadata across undo/redo without modifying other extensions.
/// The host owns copy-on-write and revision tracking; this only changes our key.
pub fn set_extension<T>(extensions: &mut BTreeMap<String, Arc<T>>, value: &Option<Arc<T>>) {
    if let Some(data) = value {
        extensions.insert(KEY.into(), data.clone());
    } else {
        extensions.remove(KEY);
    }
}

/// A chat-only save must not invalidate an edit approved for the same content.
pub fn content_revision(native: u64, metadata: Option<(u64, u64)>) -> u64 {
    metadata.filter(|(revision, _)| *revision == native).map_or(native, |(_, content)| content)
}

/// Retain the latest chat edit across undo/redo. None means untouched; Some(None)
/// means an explicit deletion that even an older undo snapshot must respect.
pub fn restore_chats<D: Clone + PartialEq>(
    doc: &mut Arc<D>,
    saved: &Arc<D>,
    edit: &Option<Option<Arc<Value>>>,
    read: impl Fn(&D) -> &BTreeMap<String, Arc<Value>>,
    write: impl Fn(&mut D) -> &mut BTreeMap<String, Arc<Value>>,
) -> bool {
    let Some(value) = edit else { return false };
    if read(doc).get(KEY) == value.as_ref() {
        return false;
    }
    set_extension(write(Arc::make_mut(doc)), value);
    if doc == saved {
        *doc = saved.clone();
    }
    true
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
    fn chat_edits_preserve_saved_identity_and_do_not_resurrect_deleted_chats() {
        let saved = Arc::new(BTreeMap::from([("other".to_owned(), Arc::new(json!(42)))]));
        let mut doc = saved.clone();
        let restore = |doc: &mut _, edit| restore_chats(doc, &saved, &edit, |d| d, |d| d);
        let chat = Some(Some(Arc::new(json!({"title":"Notes"}))));
        assert!(restore(&mut doc, chat.clone()));
        let undo = doc.clone();
        assert!(!restore(&mut doc, chat));
        assert!(Arc::ptr_eq(&doc, &undo));
        assert!(restore(&mut doc, Some(None)));
        assert!(Arc::ptr_eq(&doc, &saved));
        doc = undo;
        assert!(!restore(&mut doc, None));
        assert!(restore(&mut doc, Some(None)));
        assert!(Arc::ptr_eq(&doc, &saved));
        assert_eq!(content_revision(6, Some((6, 4))), 4);
        assert_eq!(content_revision(7, Some((6, 4))), 7);
    }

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
