//! Versioned document data, not a serialized agent, connection, permission or pending job.

use super::{Agent, AgentKey, Approval, Line, Thread, ToolDetail, Wingman};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;

mod binding;
mod merge;
mod recovery;
mod sidecar;
mod transfer;
mod ui;
mod wire;
pub(super) use binding::{Association, Binding, Recovery};
pub(super) use recovery::State as RecoveryExport;
pub use sidecar::Target as SidecarTarget;

pub use crate::project_data::{KEY, MAX_BYTES};
const VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    pub(super) name: String,
    pub(super) provider: String,
    pub(super) model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<[u8; 32]>,
}

impl From<&Agent> for Profile {
    fn from(a: &Agent) -> Self {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"Wingman destination identity v2\0");
        digest.update(a.chat_url().as_bytes());
        digest.update(a.credential_identity);
        Self { name: a.name.clone(), provider: a.provider.clone(), model: a.model.clone(), identity: Some(digest.finalize().into()) }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u32,
    current: SavedThread,
    archives: Vec<SavedThread>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedThread {
    #[serde(default)]
    id: String,
    title: String,
    draft: String,
    summary: String,
    profile: Option<Profile>,
    transcript: Vec<SavedLine>,
    history: Vec<Vec<Value>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedLine {
    speaker: String,
    text: String,
    detail: Option<SavedDetail>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedDetail {
    text: String,
    call_id: Option<String>,
}

impl SavedLine {
    fn capture(line: &Line) -> Self {
        Self {
            speaker: line.speaker.to_owned(),
            text: line.text.clone(),
            detail: line.detail.as_ref().map(|d| SavedDetail { text: d.text.clone(), call_id: d.call_id.clone() }),
        }
    }

    fn restore(self) -> Result<Line, String> {
        let speaker = match self.speaker.as_str() {
            "You" => "You",
            "Assistant" => "Assistant",
            "Assistant (partial)" => "Assistant (partial)",
            "Thinking" => "Thinking",
            "Tool" => "Tool",
            "Tool refused" => "Tool refused",
            "Applied edit" => "Applied edit",
            "Context" => "Context",
            "Wingman" => "Wingman",
            _ => return Err("The saved conversation contains an unknown message role.".into()),
        };
        Ok(Line {
            view: Default::default(),
            speaker,
            text: self.text,
            references: None,
            detail: self.detail.map(|d| ToolDetail { text: d.text, call_id: d.call_id, expanded: None }),
        })
    }
}

impl SavedThread {
    fn check_labels(title: &str, draft: &str, profile: Option<&Profile>) -> Result<(), String> {
        if title.len() > 1024 || draft.len() > 256 * 1024 || profile.is_some_and(|p| [&p.name, &p.provider, &p.model].iter().any(|s| s.len() > 4096))
        {
            return Err("Saved conversation labels or draft exceed the display limit.".into());
        }
        Ok(())
    }

    fn capture(thread: &Thread, draft: &str, agents: &[Agent]) -> Result<Self, String> {
        Self::check_labels(&thread.title, draft, thread.profile.as_ref())?;
        let saved = Self::capture_recovery(thread, draft, agents)?;
        Self::check_labels(&saved.title, &saved.draft, saved.profile.as_ref())?;
        Ok(saved)
    }

    fn capture_recovery(thread: &Thread, draft: &str, agents: &[Agent]) -> Result<Self, String> {
        let profile =
            thread.profile.clone().or_else(|| agents.iter().find(|a| thread.owner.as_ref() == Some(&AgentKey::from(*a))).map(Profile::from));
        Ok(Self {
            id: thread.id.get_or_init(merge::new_id).clone(),
            title: thread.title.clone(),
            draft: draft.to_owned(),
            summary: thread.summary.clone(),
            profile,
            transcript: thread.earlier.iter().chain(&thread.log).map(SavedLine::capture).collect(),
            history: thread.history.iter().map(|batch| wire::messages(batch)).collect::<Result<_, _>>()?,
        })
    }

    fn restore(self, agents: &[Agent]) -> Result<Thread, String> {
        Self::check_labels(&self.title, &self.draft, self.profile.as_ref())?;
        let owner = self.profile.as_ref().and_then(|profile| agents.iter().find(|a| Profile::from(*a) == *profile)).map(AgentKey::from);
        let mut transcript = self.transcript.into_iter().map(SavedLine::restore).collect::<Result<VecDeque<_>, _>>()?;
        let log = transcript.split_off(transcript.len().saturating_sub(160));
        let mut thread = Thread {
            id: std::cell::OnceCell::from(self.id),
            title: self.title,
            draft: self.draft,
            summary: self.summary,
            profile: self.profile,
            owner,
            earlier: transcript,
            log,
            history: self.history.iter().map(|batch| wire::messages(batch)).collect::<Result<_, _>>()?,
            ..Default::default()
        };
        thread.trim_log();
        Ok(thread)
    }
}

impl<S: Default> Wingman<S> {
    pub(super) fn trust_selected_profile(&mut self) {
        if self.turn.is_none()
            && let Some(agent) = self.agents.get(self.selected)
        {
            self.thread.profile = Some(Profile::from(agent));
            self.thread.owner = Some(AgentKey::from(agent));
            self.thread.revision = self.thread.revision.wrapping_add(1);
            self.approval = Approval::Ask;
        }
    }

    pub(super) fn bind_saved_profile(&mut self, thread: &mut Thread) {
        if let Some(profile) = &thread.profile
            && let Some(selected) = self.agents.iter().position(|a| Profile::from(a) == *profile)
        {
            self.selected = selected;
            thread.owner = self.agents.get(selected).map(AgentKey::from);
            self.mode = super::Mode::initial(self.agents.get(selected));
        }
    }

    /// A portable snapshot. In-flight calls become uncertain receipts, never resumable jobs.
    pub fn project_snapshot(&self) -> Result<Value, String> {
        if self.archives.len() > 1024 {
            return Err("This project has more than 1,024 archived chats. Delete earlier threads to save more.".into());
        }
        SavedThread::check_labels(&self.thread.title, &self.composer.text, self.thread.profile.as_ref())?;
        let current = self.capture_current()?;
        SavedThread::check_labels(&current.title, &current.draft, current.profile.as_ref())?;
        let archives = self.archives.iter().map(|t| SavedThread::capture(t, &t.draft, &self.agents)).collect::<Result<_, _>>()?;
        let value = serde_json::to_value(Project { version: VERSION, current, archives }).map_err(|e| e.to_string())?;
        wire::check_size(&value)?;
        Ok(value)
    }

    fn capture_current(&self) -> Result<SavedThread, String> {
        let mut current = SavedThread::capture_recovery(&self.thread, &self.composer.text, &self.agents)?;
        if let Some(turn) = &self.turn {
            let messages = wire::messages(&turn.wire)?;
            if messages.iter().any(|m| m["role"] == "assistant") {
                current.history.push(messages);
            }
            for (speaker, text) in [("Thinking", &turn.thinking), ("Assistant (partial)", &turn.partial)] {
                if !text.is_empty() {
                    current.transcript.push(SavedLine { speaker: speaker.into(), text: text.clone(), detail: None });
                }
            }
            current.transcript.push(SavedLine {
                speaker: "Wingman".into(),
                text: "Saved while a request was in progress. No request or action was resumed; verify uncertain outcomes before repeating them."
                    .into(),
                detail: None,
            });
        }
        Ok(current)
    }

    /// Validate everything before replacing the current chat. Document data never grants consent.
    pub fn restore_project(&mut self, value: &Value) -> Result<(), String> {
        let project = merge::read(value)?;
        if project.archives.len() > 1024 {
            return Err("This project has too many archived conversations to display safely.".into());
        }
        let mut thread = project.current.restore(&self.agents)?;
        let archives = project.archives.into_iter().map(|t| t.restore(&self.agents)).collect::<Result<_, _>>()?;
        self.recovery_export = Default::default();
        self.close();
        self.composer = Default::default();
        self.composer.text = std::mem::take(&mut thread.draft);
        self.bind_saved_profile(&mut thread);
        self.thread = thread;
        self.archives = archives;
        self.project_loaded = true;
        self.history_revision = self.history_revision.wrapping_add(1);
        self.approval = Approval::Ask;
        self.note = "Conversations restored from this project. Nothing has been run or sent.".into();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
