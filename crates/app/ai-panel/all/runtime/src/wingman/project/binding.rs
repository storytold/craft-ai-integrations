use super::super::{Composer, Host, Thread, Wingman};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct Binding {
    key: Option<String>,
    stamp: Option<Stamp>,
    blocked: bool,
    delete_all: bool,
    cleanup_pending: bool,
    reattach: bool,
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
    pub(super) fn detached(&self) -> bool {
        self.sidecar.as_ref().is_some_and(|state| state.detached)
    }
    pub(super) fn confirm_attachment(&mut self) {
        self.reattach = self.detached();
    }
    fn retry(&mut self) {
        if self.cleanup_pending {
            self.failure = None;
        } else {
            self.stamp = None;
        }
    }

    fn finish_cleanup<S: Default>(&mut self, host: &mut impl Host<S>) -> Result<(), String> {
        if self.cleanup_pending
            && let Some(key) = &self.key
        {
            host.store_project_conversations(key, Value::Null)?;
            self.cleanup_pending = false;
        }
        self.failure = None;
        Ok(())
    }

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
        if self.project_binding.stamp.as_ref().is_some_and(|stamp| {
            stamp.history == self.history_revision
                && stamp.current == self.thread.revision
                && stamp.draft == self.composer.text
                && stamp.pending == self.turn.as_ref().map(|t| t.wire.len())
        }) {
            return if self.project_binding.failure.is_none() { self.project_binding.finish_cleanup(host) } else { Ok(()) };
        }
        let Some(key) = self.project_binding.key.clone() else { return Ok(()) };
        // A full or read-only document must not rebuild a large snapshot on every repaint.
        self.project_binding.stamp = Some(self.project_stamp());
        if std::mem::take(&mut self.project_binding.cleanup_pending)
            && let Some(sidecar) = &mut self.project_binding.sidecar
        {
            sidecar.migrate = true;
        }
        let value = if self.project_is_empty() { Value::Null } else { self.project_snapshot()? };
        let remote = if self.project_binding.delete_all { Value::Null } else { self.project_binding.saved(host, &key)? };
        let update =
            if self.project_binding.delete_all { None } else { super::merge::merge_changes(&value, &remote, &self.project_binding.versions)? };
        let merged = update.as_ref().unwrap_or(&value);
        let changed = update.as_ref().filter(|v| **v != value).map(super::merge::read).transpose()?;
        let retained_deletion = changed.as_ref().is_some_and(|project| {
            project.archives.iter().any(|t| {
                self.project_binding.versions.contains(&t.id)
                    && !value["archives"].as_array().into_iter().flatten().any(|saved| saved["id"] == t.id)
                    && self.archives.iter().all(|saved| saved.id.get() != Some(&t.id))
            })
        });
        let versions = super::merge::versions(merged)?;
        let adopted = if let Some(project) = &changed {
            (value["current"]["id"] == merged["current"]["id"] && value["current"] != merged["current"])
                .then(|| project.current.clone().restore())
                .transpose()?
        } else {
            None
        };
        let archives = changed.as_ref().map(|project| project.archives.iter().cloned().map(|t| t.restore()).collect::<Result<_, _>>()).transpose()?;
        let merged = update.unwrap_or(value);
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
        let deleted = std::mem::take(&mut self.project_binding.delete_all);
        if let Some(sidecar) = &mut self.project_binding.sidecar
            && ((sidecar.migrate && sidecar.persisted && !sidecar.volatile())
                || (deleted && host.load_project_conversations(&key).map_or(true, |value| value.is_some_and(|value| !value.is_null()))))
        {
            self.project_binding.cleanup_pending = true;
            sidecar.migrate = false;
        }
        if retained_deletion {
            self.note = "A newer saved chat from another window was retained. Review saved threads before deleting it again.".into();
        }
        self.project_binding.finish_cleanup(host)
    }

    fn load_project(&mut self, host: &impl Host<S>, key: &str, target: Option<super::SidecarTarget>) -> Result<(), String> {
        let value = if let Some(mut target) = target {
            if let Some(path) = self.project_paths.get(key) {
                target.path.clone_from(&path.path);
            }
            self.project_binding.sidecar = Some(super::sidecar::State { path: target.path.clone(), ..Default::default() });
            let mut state = super::sidecar::State::open(target, || host.load_project_conversations(key))?;
            if state.detached {
                self.project_binding.sidecar = Some(state);
                return Err("The project has changed since these chats were saved. They may belong to a different file.".into());
            }
            self.project_binding.versions = super::merge::versions(&state.value)?;
            // Persisted sessions reload the file under the write lock; only a
            // volatile or migrating one needs a second copy as its baseline.
            let baseline = if state.persisted { state.value.take() } else { state.value.clone() };
            let value = state.initial.take().unwrap_or(baseline);
            self.project_binding.sidecar = Some(state);
            value
        } else {
            let value = self.project_binding.saved(host, key)?;
            self.project_binding.versions = super::merge::versions(&value)?;
            value
        };
        if !value.is_null() {
            self.restore_project(&value)?;
        }
        Ok(())
    }

    // Save As and explicit reattachment both preserve the history at the
    // destination. Opening an unrelated document never takes this path.
    fn follow_destination(&mut self, target: super::SidecarTarget) -> Result<(), String> {
        let mut state = super::sidecar::State::destination(target)?;
        let remote = state.value.take();
        let versions = super::merge::versions(&remote)?;
        if !remote.is_null() {
            if self.project_is_empty() {
                self.restore_project(&remote)?;
            } else {
                let local = self.project_snapshot()?;
                if let Some(merged) = super::merge::merge_changes(&local, &remote, &Default::default())?
                    && merged != local
                {
                    self.restore_project(&merged)?;
                }
            }
        }
        state.migrate = self.project_binding.sidecar.as_ref().is_some_and(|s| s.migrate);
        self.project_binding.stamp = (self.project_is_empty() && !state.migrate).then(|| self.project_stamp());
        self.project_binding.sidecar = Some(state);
        self.project_binding.versions = versions;
        self.project_binding.blocked = false;
        self.project_binding.failure = None;
        Ok(())
    }

    pub(in crate::wingman) fn retry_project_save(&mut self) {
        if self.project_binding.can_retry() {
            self.project_binding.retry();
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
        if let (Some(key), Some(target)) = (&current, &sidecar)
            && !self.project_paths.contains_key(key)
        {
            self.project_paths.insert(key.clone(), Association { path: target.path.clone(), loaded: false });
        }
        let known = current.as_ref().is_some_and(|key| {
            self.unsaved_projects.contains_key(key)
                || self.project_paths.get(key).is_some_and(|saved| saved.loaded || sidecar.as_ref().is_some_and(|target| saved.path != target.path))
        });
        let key = if sidecar.is_some() && !host.project_pane_open() && current != self.project_binding.key && !known { None } else { current };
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
            self.project_binding = Binding { key: key.clone(), ..Default::default() };
            if let Some(recovered) = key.as_ref().and_then(|key| self.unsaved_projects.remove(key)) {
                self.thread = recovered.thread;
                self.archives = recovered.archives;
                self.composer = recovered.composer;
                self.project_binding = recovered.binding;
                if self.project_binding.blocked
                    && !self.project_binding.detached()
                    && host
                        .project_key()
                        .map_or(Ok(()), |key| self.project_binding.saved(host, &key).and_then(|v| super::merge::versions(&v).map(|_| ())))
                        .is_ok()
                {
                    self.project_binding.blocked = false;
                }
                self.project_binding.retry();
            } else if let Some(key) = &key {
                let loaded = self.load_project(host, key, sidecar.clone());
                if let Err(error) = loaded {
                    // Keep malformed or future-format metadata intact, never replace it with an empty chat.
                    self.project_binding.blocked = true;
                    self.project_binding.failure = Some(error);
                }
                if let Some(warning) = self.project_binding.sidecar.as_mut().and_then(|state| state.legacy_warning.take()) {
                    self.note = format!("Saved chats restored. Embedded chats could not be imported and were left unchanged: {warning}");
                }
                self.project_binding.stamp =
                    if self.project_binding.sidecar.as_ref().is_some_and(|s| s.migrate) { None } else { Some(self.project_stamp()) };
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
        let reattach = std::mem::take(&mut self.project_binding.reattach);
        if (relocating || reattach)
            && let Some(target) = sidecar
            && let Err(error) = self.follow_destination(target)
        {
            self.project_binding.blocked = true;
            self.project_binding.failure = Some(error);
        }
        if let Err(error) = self.flush_project(host) {
            self.project_binding.failure = Some(error);
        }
        if let (Some(key), Some(state)) = (&self.project_binding.key, &self.project_binding.sidecar)
            && let Some(entry) = self.project_paths.get_mut(key)
        {
            if entry.path != state.path {
                entry.path.clone_from(&state.path);
            }
            entry.loaded = true;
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
        self.project_binding.reattach = false;
        if let Some(sidecar) = &mut self.project_binding.sidecar {
            sidecar.detached = false;
        }
        self.project_binding.delete_all = true;
        self.project_binding.stamp = None;
    }
}
