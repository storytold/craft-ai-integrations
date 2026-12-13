//! Versioned document data, not a serialized agent, connection, permission or pending job.

use super::{AgentKey, Approval, Destination, Line, Thread, ToolDetail, Wingman};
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
const VERSION: u32 = 3;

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
    // Older sessions carried the provider and a credential fingerprint. Never
    // materialize it, include it in thread identities or write it back.
    #[serde(default, rename = "profile", skip_serializing)]
    _legacy_profile: Option<serde::de::IgnoredAny>,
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
    fn check_labels(title: &str, draft: &str) -> Result<(), String> {
        if title.len() > 1024 || draft.len() > 256 * 1024 {
            return Err("Saved conversation labels or draft exceed the display limit.".into());
        }
        Ok(())
    }

    fn capture(thread: &Thread, draft: &str) -> Result<Self, String> {
        Self::check_labels(&thread.title, draft)?;
        Self::capture_recovery(thread, draft)
    }

    fn capture_recovery(thread: &Thread, draft: &str) -> Result<Self, String> {
        Ok(Self {
            id: thread.id.get_or_init(merge::new_id).clone(),
            title: thread.title.clone(),
            draft: draft.to_owned(),
            summary: thread.summary.clone(),
            _legacy_profile: None,
            transcript: thread.earlier.iter().chain(&thread.log).map(SavedLine::capture).collect(),
            history: thread.history.iter().map(|batch| wire::messages(batch)).collect::<Result<_, _>>()?,
        })
    }

    fn restore(self) -> Result<Thread, String> {
        Self::check_labels(&self.title, &self.draft)?;
        let mut transcript = self.transcript.into_iter().map(SavedLine::restore).collect::<Result<VecDeque<_>, _>>()?;
        let log = transcript.split_off(transcript.len().saturating_sub(160));
        let mut thread = Thread {
            id: std::cell::OnceCell::from(self.id),
            title: self.title,
            draft: self.draft,
            summary: self.summary,
            earlier: transcript,
            log,
            history: self.history.into(),
            ..Default::default()
        };
        if thread.has_content() {
            thread.destination = Destination::Unconfirmed;
        }
        thread.trim_log();
        Ok(thread)
    }
}

impl<S: Default> Wingman<S> {
    pub(super) fn trust_selected_profile(&mut self) {
        if self.turn.is_none()
            && let Some(agent) = self.agents.get(self.selected)
        {
            self.thread.destination = Destination::Approved(AgentKey::from(agent));
            self.approval = Approval::Ask;
        }
    }

    /// A portable snapshot. In-flight calls become uncertain receipts, never resumable jobs.
    pub fn project_snapshot(&self) -> Result<Value, String> {
        if self.archives.len() > 1024 {
            return Err("This project has more than 1,024 archived chats. Delete earlier threads to save more.".into());
        }
        SavedThread::check_labels(&self.thread.title, &self.composer.text)?;
        let current = self.capture_current()?;
        let archives = self.archives.iter().map(|t| SavedThread::capture(t, &t.draft)).collect::<Result<_, _>>()?;
        let value = serde_json::to_value(Project { version: VERSION, current, archives }).map_err(|e| e.to_string())?;
        wire::check_size(&value)?;
        Ok(value)
    }

    fn capture_current(&self) -> Result<SavedThread, String> {
        let mut current = SavedThread::capture_recovery(&self.thread, &self.composer.text)?;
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
        let mut thread = project.current.restore()?;
        let archives = project.archives.into_iter().map(SavedThread::restore).collect::<Result<_, _>>()?;
        self.recovery_export = Default::default();
        self.close();
        self.composer = Default::default();
        self.composer.text = std::mem::take(&mut thread.draft);
        self.thread = thread;
        self.archives = archives;
        self.history_revision = self.history_revision.wrapping_add(1);
        self.approval = Approval::Ask;
        self.note = "Conversations restored from this project. Nothing has been run or sent.".into();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
