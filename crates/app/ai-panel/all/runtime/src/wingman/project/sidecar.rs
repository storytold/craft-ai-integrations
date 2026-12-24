//! Conversation storage is independent of the native document and never resumes a job.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

pub(super) const LIMIT: usize = super::MAX_BYTES + 4096;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    format: String,
    version: u32,
    revision: String,
    updated_at_unix_ms: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_stamp: Option<String>,
    conversations: T,
}

pub(super) fn export(value: &Value) -> Result<String, String> {
    encode(value, None)
}

fn encode(value: &Value, project_stamp: Option<String>) -> Result<String, String> {
    super::wire::check_size(value)?;
    #[cfg(not(target_arch = "wasm32"))]
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis().to_string();
    #[cfg(target_arch = "wasm32")]
    let stamp = format!("{:.0}", js_sys::Date::now());
    let envelope = Envelope {
        format: "wingman.session".into(),
        version: 1,
        revision: super::merge::new_id(),
        updated_at_unix_ms: stamp,
        project_stamp,
        conversations: value,
    };
    let text = serde_json::to_string(&envelope).map_err(|e| e.to_string())?;
    if text.len() > LIMIT {
        return Err("The Wingman session exceeds its file size limit.".into());
    }
    Ok(text)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Value, String> {
    decode_stored(bytes).map(|(value, _)| value)
}

fn decode_stored(bytes: &[u8]) -> Result<(Value, Option<String>), String> {
    if bytes.len() > LIMIT {
        return Err("The Wingman session exceeds 16 MiB.".into());
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|e| format!("Cannot read the Wingman session: {e}"))?;
    let (value, stamp) = if value.get("format").is_some() {
        let envelope: Envelope<Value> = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if envelope.format != "wingman.session" || envelope.version != 1 {
            return Err("This Wingman session needs a newer or different reader; it was left unchanged.".into());
        }
        (envelope.conversations, envelope.project_stamp)
    } else {
        (value, None)
    };
    Ok((portable(value)?, stamp))
}

// Keep only the same fields used for thread identity and conflict resolution.
// Null is a deletion marker, distinct from a missing or empty session.
fn portable(value: Value) -> Result<Value, String> {
    if value.is_null() {
        return Ok(value);
    }
    let project = super::merge::read(&value)?;
    drop(value);
    let clean = serde_json::to_value(project).map_err(|e| e.to_string())?;
    super::wire::check_size(&clean)?;
    Ok(clean)
}

#[cfg(not(target_arch = "wasm32"))]
mod native;

#[derive(Clone)]
pub struct Target {
    pub path: Option<PathBuf>,
    pub reset: bool,
}

impl Target {
    /// Desktop privacy edits call this before committing, even with the pane closed.
    pub fn clear_adjacent(path: &str) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        return native::clear(std::path::Path::new(path));
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            Ok(())
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) path: Option<PathBuf>,
    pub(super) value: Value,
    // Migration must not replace the disk observation used by compare-and-swap.
    pub(super) initial: Option<Value>,
    pub(super) migrate: bool,
    pub(super) persisted: bool,
    pub(super) detached: bool,
    pub(super) legacy_warning: Option<String>,
}

impl State {
    pub(super) fn volatile(&self) -> bool {
        cfg!(target_arch = "wasm32") || self.path.is_none()
    }

    pub(super) fn reset(target: &Target) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &target.path {
            native::clear(path)?;
        }
        #[cfg(target_arch = "wasm32")]
        let _ = target;
        Ok(())
    }
    pub(super) fn load(&mut self) -> Result<Value, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.path {
            return match native::read(path)? {
                Some(value) => {
                    self.persisted = true;
                    Ok(value)
                }
                None if self.persisted => Err("The adjacent session was removed. Export your chats or reload before recreating it.".into()),
                None => Ok(self.value.clone()),
            };
        }
        Ok(self.value.clone())
    }

    pub(super) fn store(&mut self, expected: &Value, value: Value) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        let _ = expected;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.path {
            native::store(path, expected, &value, self.persisted)?;
            self.persisted = true;
            self.value = Value::Null;
            return Ok(());
        }
        self.value = value;
        Ok(())
    }

    pub(super) fn erase(&mut self, value: Value) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.path {
            native::erase(path, &value)?;
            self.persisted = true;
            self.value = Value::Null;
            return Ok(());
        }
        self.value = value;
        Ok(())
    }

    pub(super) fn open(target: Target, legacy: impl FnOnce() -> Result<Option<Value>, String>) -> Result<Self, String> {
        Self::open_with(target, legacy, false)
    }

    pub(super) fn destination(target: Target) -> Result<Self, String> {
        Self::open_with(target, || Ok(None), true)
    }

    fn open_with(target: Target, legacy: impl FnOnce() -> Result<Option<Value>, String>, intentional: bool) -> Result<Self, String> {
        #[cfg(target_arch = "wasm32")]
        let _ = intentional;
        let mut state = Self { path: target.path, ..Default::default() };
        if target.reset {
            // A privacy reset must not reimport the previous file's private conversation.
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(path) = &state.path {
                native::clear(path)?;
            }
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(path) = &state.path
                && let Some((value, stamp)) = native::read_stored(path)?
            {
                state.persisted = true;
                if !intentional && !value.is_null() && stamp.is_some() && stamp != native::project_stamp(path)? {
                    state.detached = true;
                    return Ok(state);
                }
                state.value = value;
                let imported = legacy().and_then(|legacy| {
                    if let Some(value) = &legacy {
                        super::merge::versions(value)?;
                    }
                    Ok(legacy)
                });
                let legacy = match imported {
                    Ok(value) => value,
                    Err(error) => {
                        state.legacy_warning = Some(error);
                        return Ok(state);
                    }
                };
                if let Some(legacy) = legacy.filter(|value| !value.is_null()) {
                    // A persisted null records deletion; stale embedded chats must not revive it.
                    if !state.value.is_null() {
                        match super::merge::reconcile(state.value.clone(), &legacy, &Default::default()) {
                            Ok(value) => state.initial = Some(value),
                            Err(error) => {
                                state.legacy_warning = Some(error);
                                return Ok(state);
                            }
                        }
                    }
                    state.migrate = true;
                }
                return Ok(state);
            }
            state.value = portable(legacy()?.unwrap_or(Value::Null))?;
            state.migrate = !state.value.is_null();
        }
        Ok(state)
    }
}
