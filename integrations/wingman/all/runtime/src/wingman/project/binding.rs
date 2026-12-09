use super::super::{Composer, Host, Thread, Wingman};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct Binding {
    key: Option<String>,
    stamp: Option<Stamp>,
    blocked: bool,
    delete_all: bool,
    versions: super::merge::Versions,
    pub(crate) failure: Option<String>,
}

pub(crate) struct Recovery {
    pub(super) thread: Thread,
    pub(super) archives: VecDeque<Thread>,
    pub(super) composer: Composer,
    pub(super) binding: Binding,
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
        let merged = if self.project_binding.delete_all {
            value.clone()
        } else {
            let remote = host.load_project_conversations(&key)?.unwrap_or(Value::Null);
            super::merge::reconcile(value.clone(), &remote, &self.project_binding.versions)?
        };
        let changed = (value != merged && !merged.is_null()).then(|| super::merge::read(&merged)).transpose()?;
        let retained_deletion = changed.as_ref().is_some_and(|project| {
            project.archives.iter().any(|t| {
                self.project_binding.versions.contains(&t.id)
                    && !value["archives"].as_array().into_iter().flatten().any(|saved| saved["id"] == t.id)
                    && self.archives.iter().all(|saved| saved.id.get() != Some(&t.id))
            })
        });
        let versions = super::merge::versions(&merged)?;
        let adopted = if let Some(project) = &changed {
            (value["current"]["id"] == merged["current"]["id"] && value["current"] != merged["current"])
                .then(|| project.current.clone().restore(&self.agents))
                .transpose()?
        } else {
            None
        };
        let archives = changed
            .as_ref()
            .map(|project| project.archives.iter().cloned().map(|t| t.restore(&self.agents)).collect::<Result<_, _>>())
            .transpose()?;
        host.store_project_conversations(&key, merged)?;
        if let Some(mut thread) = adopted {
            self.close();
            self.composer = Default::default();
            self.composer.text = std::mem::take(&mut thread.draft);
            self.bind_saved_profile(&mut thread);
            self.thread = thread;
        } else if let Some(project) = &changed {
            self.thread.id = std::cell::OnceCell::from(project.current.id.clone());
        }
        if let Some(archives) = archives {
            self.archives = archives;
            self.history_revision = self.history_revision.wrapping_add(1);
        }
        self.project_binding.versions = versions;
        self.project_binding.stamp = Some(self.project_stamp());
        self.project_binding.failure = None;
        self.project_binding.delete_all = false;
        if retained_deletion {
            self.note = "A newer saved chat from another window was retained. Review saved threads before deleting it again.".into();
        }
        Ok(())
    }

    pub(in crate::wingman) fn retry_project_save(&mut self) {
        if self.project_binding.can_retry() {
            self.project_binding.stamp = None;
        }
    }

    /// Run even for a hidden pane. Conversation data belongs to the document, not its paint cycle.
    pub fn sync_project(&mut self, host: &mut impl Host<S>) {
        let parked = self.unsaved_projects.len();
        self.unsaved_projects.retain(|key, _| !host.project_conversations_revoked(key));
        if self.unsaved_projects.len() != parked {
            self.recovery_export = Default::default();
        }
        let key = host.project_key();
        if key != self.project_binding.key {
            self.recovery_export = Default::default();
            let revoked = self.project_binding.key.as_ref().is_some_and(|key| host.project_conversations_revoked(key));
            self.close();
            // The host may still own the previous project in another tab. Never write to the
            // new active document using the previous conversation's identity.
            if !revoked && let Err(error) = self.flush_project(host) {
                self.project_binding.failure = Some(error);
            }
            let previous = Recovery {
                thread: std::mem::take(&mut self.thread),
                archives: std::mem::take(&mut self.archives),
                composer: std::mem::take(&mut self.composer),
                binding: std::mem::take(&mut self.project_binding),
            };
            if !revoked
                && previous.binding.failure.is_some()
                && let Some(key) = &previous.binding.key
            {
                self.unsaved_projects.insert(key.clone(), previous);
            }
            self.project_loaded = false;
            self.project_binding = Binding { key: key.clone(), ..Default::default() };
            if let Some(recovered) = key.as_ref().and_then(|key| self.unsaved_projects.remove(key)) {
                let mut thread = recovered.thread;
                self.bind_saved_profile(&mut thread);
                self.thread = thread;
                self.archives = recovered.archives;
                self.composer = recovered.composer;
                self.project_binding = recovered.binding;
                if self.project_binding.blocked
                    && host
                        .load_project_conversations(key.as_deref().unwrap_or_default())
                        .and_then(|v| super::merge::versions(&v.unwrap_or(Value::Null)))
                        .is_ok()
                {
                    self.project_binding.blocked = false;
                }
                self.project_loaded = true;
                self.project_binding.stamp = None;
            } else if let Some(key) = &key {
                let loaded = host.load_project_conversations(key).and_then(|value| {
                    value.filter(|v| !v.is_null()).map_or(Ok(()), |value| {
                        self.restore_project(&value)?;
                        self.project_binding.versions = super::merge::versions(&value)?;
                        Ok(())
                    })
                });
                if let Err(error) = loaded {
                    // Keep malformed or future-format metadata intact, never replace it with an empty chat.
                    self.project_binding.blocked = true;
                    self.project_binding.failure = Some(error);
                }
                self.project_binding.stamp = Some(self.project_stamp());
            }
        }
        if let Err(error) = self.flush_project(host) {
            self.project_binding.failure = Some(error);
        }
    }

    pub(in crate::wingman) fn delete_project_chats(&mut self) {
        self.recovery_export = Default::default();
        self.close();
        self.thread = Default::default();
        self.archives.clear();
        self.composer = Default::default();
        self.history_revision = self.history_revision.wrapping_add(1);
        self.composer.request_focus();
        self.project_binding.blocked = false;
        self.project_binding.delete_all = true;
        self.project_binding.stamp = None;
    }
}
