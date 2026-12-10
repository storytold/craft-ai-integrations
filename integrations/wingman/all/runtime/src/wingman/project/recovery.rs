//! A frozen, single-pass export. Copying later parts never serializes live history again.
use super::{Project, SavedThread, VERSION};
use crate::Labels;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const PART_BYTES: usize = 256 * 1024;

struct Export {
    parts: Vec<String>,
    digest: String,
}

impl Export {
    fn new(value: &impl Serialize, width: usize) -> Result<Self, String> {
        if width < 4 {
            return Err("Recovery parts must fit a UTF-8 character.".into());
        }
        struct Parts {
            parts: Vec<String>,
            pending: Vec<u8>,
            width: usize,
            digest: Sha256,
        }
        impl Write for Parts {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.digest.update(bytes);
                let mut rest = bytes;
                while !rest.is_empty() {
                    let take = rest.len().min(self.width + 3 - self.pending.len());
                    self.pending.extend_from_slice(&rest[..take]);
                    rest = &rest[take..];
                    if self.pending.len() >= self.width {
                        let valid = match std::str::from_utf8(&self.pending) {
                            Ok(text) => text,
                            Err(e) if e.error_len().is_none() => std::str::from_utf8(&self.pending[..e.valid_up_to()]).map_err(io::Error::other)?,
                            Err(e) => return Err(io::Error::other(e)),
                        };
                        let end = valid.floor_char_boundary(self.width.min(valid.len()));
                        let tail = self.pending.split_off(end);
                        let part = std::mem::replace(&mut self.pending, tail);
                        self.parts.push(String::from_utf8(part).map_err(io::Error::other)?);
                    }
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut output = Parts { parts: Vec::new(), pending: Vec::new(), width, digest: Sha256::new() };
        serde_json::to_writer(&mut output, value).map_err(|e| e.to_string())?;
        if !output.pending.is_empty() {
            output.parts.push(String::from_utf8(output.pending).map_err(|e| e.to_string())?);
        }
        Ok(Self { parts: output.parts, digest: super::merge::identity(output.digest.finalize().into()) })
    }

    fn part(&self, index: usize) -> Result<String, String> {
        let text = self.parts.get(index).ok_or("This part is past the end of the thread.")?;
        serde_json::to_string(&serde_json::json!({
            "format":"wingman.recovery-part", "version":1, "part":index + 1,
            "nextPart":(index+1<self.parts.len()).then_some(index+2), "sha256":self.digest, "json":text
        }))
        .map_err(|e| e.to_string())
    }
}

#[derive(Default)]
pub(in crate::wingman) struct State {
    key: String,
    selected: usize,
    number: usize,
    export: Option<Export>,
}

impl State {
    pub(in crate::wingman) fn forget(&mut self, key: &str) {
        if self.key == key {
            *self = Self::default();
        }
    }

    fn follow(&mut self, count: usize, identity: &impl Fn(usize) -> String) {
        if self.export.is_some() {
            if let Some(index) = (0..count).find(|&index| identity(index) == self.key) {
                self.selected = index;
            } else {
                *self = Self::default();
            }
        }
        self.selected = self.selected.min(count.saturating_sub(1));
    }
}

pub(super) fn menu(
    ui: &mut egui::Ui,
    labels: &impl Labels,
    state: &mut State,
    count: usize,
    title: impl Fn(usize) -> String,
    identity: impl Fn(usize) -> String,
    capture: impl Fn(usize) -> Result<SavedThread, String>,
) -> Option<Result<String, String>> {
    let mut copied = None;
    ui.menu_button(labels.tr("Copy recovery parts…"), |ui| {
        ui.label(labels.tr("The first copy freezes this thread for the entire export. Save every part and concatenate their json fields in order; only join matching sha256 values. Start a new export to include later messages."));
        state.follow(count, &identity);
        egui::ComboBox::from_label(labels.tr("Thread")).selected_text(title(state.selected)).show_ui(ui, |ui| {
            for index in 0..count { ui.selectable_value(&mut state.selected, index, title(index)); }
        });
        let key = identity(state.selected);
        if state.key != key {
            *state = State { key, selected: state.selected, number: 1, ..Default::default() };
        }
        if ui.button(labels.tr("Start a new recovery export")).clicked() {
            state.export = None;
            state.number = 1;
        }
        ui.horizontal(|ui| {
            let label = ui.label(labels.tr("Part"));
            let max = state.export.as_ref().map_or(1, |e| e.parts.len()).max(1);
            ui.add(egui::DragValue::new(&mut state.number).range(1..=max)).labelled_by(label.id);
            if ui.button(labels.tr("Copy part as JSON")).clicked() {
                copied = Some((|| {
                    if state.export.is_none() {
                        let thread = capture(state.selected)?;
                        state.export = Some(Export::new(&Project { version: VERSION, current: thread, archives: Vec::new() }, PART_BYTES)?);
                    }
                    state.export.as_ref().ok_or("No recovery export is available.")?.part(state.number.saturating_sub(1))
                })());
            }
        });
    });
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_export_follows_its_thread_into_the_archive() {
        let mut pane = crate::wingman::Wingman::<()>::default();
        pane.thread.line("You", "Before export");
        let saved = pane.capture_current().unwrap();
        pane.recovery_export = State { key: saved.id.clone(), selected: 0, number: 1, export: Some(Export::new(&saved, 17).unwrap()) };
        let original = pane.recovery_export.export.as_ref().unwrap().part(0).unwrap();
        pane.thread.line("Assistant", "After export");
        pane.fresh();
        let keys = ["new".to_owned(), pane.archives[0].id.get().unwrap().clone()];
        pane.recovery_export.follow(keys.len(), &|index| keys[index].clone());
        assert_eq!(pane.recovery_export.selected, 1);
        assert_eq!(pane.recovery_export.export.as_ref().unwrap().part(0).unwrap(), original);
        pane.recovery_export.forget("an unrelated thread");
        assert!(pane.recovery_export.export.is_some());
        pane.recovery_export.follow(1, &|_| "new".to_owned());
        assert!(pane.recovery_export.export.is_none());
    }

    #[test]
    fn one_snapshot_reassembles_exact_unicode_json() {
        let value = serde_json::json!({"draft":"λ🐢\n\"\\".repeat(200),"earlier":[{"tool":"result"}]});
        let expected = serde_json::to_vec(&value).unwrap();
        let export = Export::new(&value, 17).unwrap();
        let mut restored = String::new();
        for index in 0..export.parts.len() {
            let part: serde_json::Value = serde_json::from_str(&export.part(index).unwrap()).unwrap();
            let text = part["json"].as_str().unwrap();
            assert!(text.len() <= 17);
            restored.push_str(text);
            assert_eq!(part["sha256"], super::super::merge::identity(Sha256::digest(&expected).into()));
        }
        assert_eq!(restored.as_bytes(), expected);
        assert!(export.part(usize::MAX).is_err());
        assert!(Export::new(&value, 1).is_err());
    }

    #[test]
    fn recovery_keeps_a_frozen_export_beyond_project_storage_limits() {
        let mut pane = crate::wingman::Wingman::<()>::default();
        pane.thread.line("You", "x".repeat(super::super::MAX_BYTES + 1));
        assert!(pane.project_snapshot().unwrap_err().contains("16 MiB"));
        let saved = pane.capture_current().unwrap();
        let export = Export::new(&Project { version: VERSION, current: saved, archives: Vec::new() }, PART_BYTES).unwrap();
        pane.thread.line("You", "A later message");
        let last: serde_json::Value = serde_json::from_str(&export.part(export.parts.len() - 1).unwrap()).unwrap();
        assert!(last["nextPart"].is_null());
        assert!(!last["json"].as_str().unwrap().contains("A later message"));
    }
}
