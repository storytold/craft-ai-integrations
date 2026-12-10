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
    sidecar: Option<super::sidecar::State>,
    pub(crate) failure: Option<String>,
}

pub(crate) struct Recovery {
    pub(super) thread: Thread,
    pub(super) archives: VecDeque<Thread>,
    pub(super) composer: Composer,
    pub(super) binding: Binding,
}

pub(crate) struct Association {
    path: Option<std::path::PathBuf>,
    loaded: bool,
}

impl Binding {
    fn saved<S: Default>(&mut self, host: &impl Host<S>, key: &str) -> Result<Value, String> {
        self.sidecar.as_mut().map_or_else(|| host.load_project_conversations(key).map(|v| v.unwrap_or(Value::Null)), super::sidecar::State::load)
    }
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
        let remote = if self.project_binding.delete_all { Value::Null } else { self.project_binding.saved(host, &key)? };
        let merged = if self.project_binding.delete_all {
            value.clone()
        } else {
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
        if let Some(sidecar) = &mut self.project_binding.sidecar {
            if self.project_binding.delete_all {
                sidecar.erase(merged)?;
            } else {
                // Compare the original observation under the lock; a merge may allocate fork IDs.
                sidecar.store(&remote, merged)?;
            }
        } else {
            host.store_project_conversations(&key, merged)?;
        }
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
        // The sidecar commit is already durable, even if legacy cleanup needs a retry.
        if let Some(sidecar) = &mut self.project_binding.sidecar
            && ((sidecar.migrate && sidecar.persisted && !sidecar.volatile())
                || (self.project_binding.delete_all
                    && host.load_project_conversations(&key).map_or(true, |value| value.is_some_and(|value| !value.is_null()))))
        {
            host.store_project_conversations(&key, Value::Null)?;
            sidecar.migrate = false;
        }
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
        self.project_paths.retain(|key, _| !host.project_conversations_revoked(key));
        if self.unsaved_projects.len() != parked {
            self.recovery_export = Default::default();
        }
        let current = host.project_key();
        let mut sidecar = host.project_sidecar();
        if let (Some(key), Some(target)) = (&current, sidecar.as_mut().filter(|target| target.reset)) {
            if self.sidecar_resets.contains(key) {
                target.reset = false;
            } else {
                match super::sidecar::State::reset(target) {
                    Ok(()) => {
                        self.sidecar_resets.insert(key.clone());
                        target.reset = false;
                    }
                    Err(error) => self.note = format!("Could not clear the adjacent session after the privacy reset: {error}"),
                }
            }
        }
        if let (Some(key), Some(target)) = (&current, &sidecar) {
            self.project_paths.entry(key.clone()).or_insert_with(|| Association { path: target.path.clone(), loaded: false });
        }
        let known = current.as_ref().is_some_and(|key| {
            self.unsaved_projects.contains_key(key)
                || self.project_paths.get(key).is_some_and(|saved| saved.loaded || sidecar.as_ref().is_some_and(|target| saved.path != target.path))
        });
        let key =
            if sidecar.is_some() && !host.project_pane_open() && current != self.project_binding.key && !known { None } else { current.clone() };
        if key != self.project_binding.key {
            self.recovery_export = Default::default();
            self.session_import.clear();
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
            let volatile = previous.binding.sidecar.as_ref().is_some_and(super::sidecar::State::volatile)
                && (previous.thread.has_content() || !previous.composer.text.is_empty() || !previous.archives.is_empty());
            if !revoked
                && (previous.binding.failure.is_some() || volatile)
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
                        .project_key()
                        .map_or(Ok(()), |key| self.project_binding.saved(host, &key).and_then(|v| super::merge::versions(&v).map(|_| ())))
                        .is_ok()
                {
                    self.project_binding.blocked = false;
                }
                self.project_loaded = true;
                self.project_binding.stamp = None;
            } else if let Some(key) = &key {
                let loaded = (|| {
                    if let Some(mut target) = sidecar.clone() {
                        if let Some(path) = self.project_paths.get(key) {
                            target.path.clone_from(&path.path);
                        }
                        self.project_binding.sidecar = Some(super::sidecar::State { path: target.path.clone(), ..Default::default() });
                        let mut state = super::sidecar::State::open(target, || host.load_project_conversations(key))?;
                        let versions = super::merge::versions(&state.value)?;
                        let value = state.initial.take().unwrap_or_else(|| state.value.clone());
                        self.project_binding.sidecar = Some(state);
                        return Ok((value, versions));
                    }
                    let value = self.project_binding.saved(host, key)?;
                    let versions = super::merge::versions(&value)?;
                    Ok((value, versions))
                })()
                .and_then(|(value, versions)| {
                    if !value.is_null() {
                        self.restore_project(&value)?;
                    }
                    self.project_binding.versions = versions;
                    Ok(())
                });
                if let Err(error) = loaded {
                    // Keep malformed or future-format metadata intact, never replace it with an empty chat.
                    self.project_binding.blocked = true;
                    self.project_binding.failure = Some(error);
                }
                if let Some(warning) = self.project_binding.sidecar.as_mut().and_then(|state| state.legacy_warning.take()) {
                    self.note = format!("Saved chats restored. Embedded chats could not be imported and were left unchanged: {warning}");
                }
                self.project_binding.stamp = if self.project_binding.sidecar.as_ref().is_some_and(|s| s.migrate)
                    || (self.project_binding.sidecar.is_some() && !self.project_is_empty())
                {
                    None
                } else {
                    Some(self.project_stamp())
                };
            }
        }
        let relocating = key == self.project_binding.key
            && self.project_binding.sidecar.as_ref().zip(sidecar.as_ref()).is_some_and(|(state, target)| state.path != target.path);
        if relocating && self.project_binding.delete_all {
            self.project_binding.stamp = None;
            if let Err(error) = self.flush_project(host) {
                self.project_binding.failure = Some(error);
                return;
            }
        }
        if key == self.project_binding.key
            && let (Some(state), Some(target)) = (&self.project_binding.sidecar, &sidecar)
            && state.path != target.path
        {
            self.project_binding.stamp = None;
            let migrate = state.migrate;
            let relocated = (|| {
                let mut state = super::sidecar::State::open(target.clone(), || Ok(None))?;
                let remote = state.value.clone();
                let versions = super::merge::versions(&remote)?;
                let local = if self.project_is_empty() { Value::Null } else { self.project_snapshot()? };
                let merged = if local.is_null() {
                    remote.clone()
                } else if remote.is_null() {
                    local.clone()
                } else {
                    super::merge::reconcile(local.clone(), &remote, &Default::default())?
                };
                if merged != local && !merged.is_null() {
                    self.restore_project(&merged)?;
                }
                state.migrate = migrate;
                Ok::<_, String>((state, versions))
            })();
            match relocated {
                Ok((state, versions)) => {
                    self.project_binding.sidecar = Some(state);
                    self.project_binding.versions = versions;
                    self.project_binding.blocked = false;
                    self.project_binding.failure = None;
                    self.project_binding.delete_all = false;
                    if self.project_is_empty() && !self.project_binding.sidecar.as_ref().is_some_and(|state| state.migrate) {
                        self.project_binding.stamp = Some(self.project_stamp());
                    }
                }
                Err(error) => {
                    self.project_binding.blocked = true;
                    self.project_binding.failure = Some(error);
                }
            }
        }
        if let Err(error) = self.flush_project(host) {
            self.project_binding.failure = Some(error);
        }
        if let (Some(key), Some(state)) = (&self.project_binding.key, &self.project_binding.sidecar) {
            self.project_paths.insert(key.clone(), Association { path: state.path.clone(), loaded: true });
        }
    }

    pub(in crate::wingman) fn delete_project_chats(&mut self) {
        self.recovery_export = Default::default();
        self.session_import.clear();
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
