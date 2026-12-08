use super::super::{Host, Wingman};
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Binding {
    key: Option<String>,
    stamp: Option<Stamp>,
    blocked: bool,
    pub(crate) failure: Option<String>,
}

impl Binding {
    pub(crate) fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
    pub(crate) fn can_retry(&self) -> bool {
        !self.blocked
    }
}

#[derive(PartialEq, Eq)]
struct Stamp {
    history: u64,
    current: u64,
    draft: String,
    pending: Option<usize>,
}

impl<S: Default> Wingman<S> {
    fn project_stamp(&self) -> Stamp {
        Stamp {
            history: self.history_revision,
            current: self.thread.revision,
            draft: self.composer.text.clone(),
            // Persist completed messages and tool receipts, not a whole project per token.
            pending: self.turn.as_ref().map(|t| t.wire.len()),
        }
    }

    fn project_is_empty(&self) -> bool {
        !self.thread.has_content() && self.composer.text.is_empty() && self.archives.is_empty() && self.turn.is_none()
    }

    fn flush_project(&mut self, host: &mut impl Host<S>) -> Result<(), String> {
        if self.project_binding.blocked {
            return Ok(());
        }
        let Some(key) = self.project_binding.key.clone() else { return Ok(()) };
        let stamp = self.project_stamp();
        if self.project_binding.stamp.as_ref() == Some(&stamp) {
            return Ok(());
        }
        // A full or read-only document must not rebuild a large snapshot on every repaint.
        self.project_binding.stamp = Some(stamp);
        let value = if self.project_is_empty() { Value::Null } else { self.project_snapshot()? };
        host.store_project_conversations(&key, value)?;
        self.project_binding.failure = None;
        Ok(())
    }

    pub(in crate::wingman) fn retry_project_save(&mut self) {
        if self.project_binding.can_retry() {
            self.project_binding.stamp = None;
        }
    }

    /// Run even for a hidden pane. Conversation data belongs to the document, not its paint cycle.
    pub fn sync_project(&mut self, host: &mut impl Host<S>) {
        let key = host.project_key();
        if key != self.project_binding.key {
            self.close();
            // The host may still own the previous project in another tab. Never write to the
            // new active document using the previous conversation's identity.
            let _ = self.flush_project(host);
            self.thread = Default::default();
            self.archives.clear();
            self.composer = Default::default();
            self.project_loaded = false;
            self.project_binding = Binding { key: key.clone(), ..Default::default() };
            if let Some(key) = &key {
                let loaded = host
                    .load_project_conversations(key)
                    .and_then(|value| value.filter(|v| !v.is_null()).map_or(Ok(()), |value| self.restore_project(&value)));
                if let Err(error) = loaded {
                    // Keep malformed or future-format metadata intact, never replace it with an empty chat.
                    self.project_binding.blocked = true;
                    self.project_binding.failure = Some(error);
                }
            }
            self.project_binding.stamp = Some(self.project_stamp());
        }
        if let Err(error) = self.flush_project(host) {
            self.project_binding.failure = Some(error);
        }
    }

    pub(in crate::wingman) fn delete_project_chats(&mut self) {
        self.close();
        self.thread = Default::default();
        self.archives.clear();
        self.composer = Default::default();
        self.history_revision = self.history_revision.wrapping_add(1);
        self.composer.request_focus();
        self.project_binding.blocked = false;
        self.project_binding.stamp = None;
    }
}
