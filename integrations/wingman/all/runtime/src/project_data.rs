//! Bounded, inert project metadata, available without a panel or agent transport.
use serde_json::Value;

pub const KEY: &str = "wingman.conversations";
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

pub fn check_size(value: &Value) -> Result<(), String> {
    let mut stack = vec![(value, 0)];
    let mut bytes = 0usize;
    while let Some((value, depth)) = stack.pop() {
        if depth > 64 {
            return Err("Saved conversations are nested too deeply.".into());
        }
        bytes = bytes.saturating_add(8);
        match value {
            Value::String(s) => bytes = bytes.saturating_add(s.len()),
            Value::Array(items) => stack.extend(items.iter().map(|v| (v, depth + 1))),
            Value::Object(fields) => {
                for (key, value) in fields {
                    bytes = bytes.saturating_add(key.len());
                    stack.push((value, depth + 1));
                }
            }
            _ => {}
        }
        if bytes > MAX_BYTES {
            return Err("Saved conversations exceed 16 MiB. Remove earlier threads to save more.".into());
        }
    }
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
