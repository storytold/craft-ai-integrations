use super::{Project, SavedThread, VERSION};
use crate::Labels;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const PART_BYTES: usize = 256 * 1024;

// Serialize only the requested window. Even a single oversized message never creates a
// second complete JSON string, and part boundaries do not split a UTF-8 character.
fn window(value: &impl Serialize, part: usize, width: usize) -> Result<(String, bool, [u8; 32]), String> {
    if width < 4 {
        return Err("Recovery parts must fit a UTF-8 character.".into());
    }
    let start = part.checked_mul(width).ok_or("Recovery part number is too large.")?;
    let end = start.checked_add(width).ok_or("Recovery part number is too large.")?;
    let stop = end.checked_add(4).ok_or("Recovery part number is too large.")?;
    struct Window {
        start: usize,
        stop: usize,
        position: usize,
        bytes: Vec<u8>,
        digest: Sha256,
    }
    impl Write for Window {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let next = self.position.checked_add(bytes.len()).ok_or_else(|| io::Error::other("recovery size overflow"))?;
            let from = self.start.max(self.position);
            let to = self.stop.min(next);
            if from < to {
                self.bytes.extend_from_slice(&bytes[from - self.position..to - self.position]);
            }
            self.position = next;
            self.digest.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Window { start, stop, position: 0, bytes: Vec::new(), digest: Sha256::new() };
    serde_json::to_writer(&mut writer, value).map_err(|e| e.to_string())?;
    if writer.bytes.is_empty() {
        return Err("This part is past the end of the thread.".into());
    }
    let continuation = |byte: &u8| byte & 0xc0 == 0x80;
    let first = writer.bytes.iter().take_while(|byte| continuation(byte)).count();
    let mut last = width.min(writer.bytes.len());
    while writer.bytes.get(last).is_some_and(continuation) {
        last += 1;
    }
    let more = writer.position > start + last;
    let digest = writer.digest.finalize().into();
    String::from_utf8(writer.bytes[first..last].to_vec()).map(|text| (text, more, digest)).map_err(|e| e.to_string())
}

fn part(thread: SavedThread, index: usize) -> Result<String, String> {
    let (text, more, digest) = window(&Project { version: VERSION, current: thread, archives: Vec::new() }, index, PART_BYTES)?;
    serde_json::to_string(&serde_json::json!({
        "format":"wingman.recovery-part", "version":1, "part":index + 1,
        "nextPart":more.then_some(index + 2), "sha256":super::merge::identity(digest), "json":text
    }))
    .map_err(|e| e.to_string())
}

pub(super) fn menu(
    ui: &mut egui::Ui,
    labels: &impl Labels,
    count: usize,
    title: impl Fn(usize) -> String,
    capture: impl Fn(usize) -> Result<SavedThread, String>,
) -> Option<Result<String, String>> {
    let mut copied = None;
    ui.menu_button(labels.tr("Copy recovery parts…"), |ui| {
        ui.label(labels.tr("Save each copied part before copying the next. Only join parts with the same sha256; concatenate their json fields in part order to reconstruct one thread. nextPart is null at the end."));
        let id = ui.make_persistent_id("recovery-parts");
        let (mut selected, mut number) = ui.ctx().data_mut(|data| data.get_temp::<(usize, usize)>(id).unwrap_or((0, 1)));
        selected = selected.min(count.saturating_sub(1));
        let before = selected;
        egui::ComboBox::from_label(labels.tr("Thread")).selected_text(title(selected)).show_ui(ui, |ui| {
            for index in 0..count {
                ui.selectable_value(&mut selected, index, title(index));
            }
        });
        if selected != before {
            number = 1;
        }
        ui.horizontal(|ui| {
            let label = ui.label(labels.tr("Part"));
            ui.add(egui::DragValue::new(&mut number).range(1..=usize::MAX / PART_BYTES)).labelled_by(label.id);
            if ui.button(labels.tr("Copy part as JSON")).clicked() {
                copied = Some(capture(selected).and_then(|thread| part(thread, number.saturating_sub(1))));
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(id, (selected, number)));
    });
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_parts_reassemble_exact_json_across_unicode_and_escape_boundaries() {
        let value = serde_json::json!({"draft":"λ🐢\n\"\\".repeat(200),"earlier":[{"tool":"result"}]});
        let expected = serde_json::to_vec(&value).unwrap();
        let mut restored = String::new();
        for index in 0..expected.len() {
            let (text, more, digest) = window(&value, index, 17).unwrap();
            assert_eq!(digest.as_slice(), Sha256::digest(&expected).as_slice());
            assert!(text.len() <= 20);
            restored.push_str(&text);
            if !more {
                break;
            }
        }
        assert_eq!(restored.as_bytes(), expected);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&restored).unwrap(), value);
        assert!(window(&value, expected.len(), 17).is_err());
        assert!(window(&value, usize::MAX, 17).is_err());
        assert!(window(&value, 0, 1).is_err());
        assert_ne!(window(&value, 0, 17).unwrap().2, window(&"changed", 0, 17).unwrap().2);
    }

    #[test]
    fn recovery_is_available_beyond_the_project_and_draft_storage_limits() {
        let mut pane = crate::wingman::Wingman::<()>::default();
        pane.thread.line("You", "x".repeat(super::super::MAX_BYTES + 1));
        assert!(pane.project_snapshot().unwrap_err().contains("16 MiB"));
        let saved = pane.capture_current().unwrap();
        let first: serde_json::Value = serde_json::from_str(&part(saved.clone(), 0).unwrap()).unwrap();
        let last: serde_json::Value = serde_json::from_str(&part(saved, super::super::MAX_BYTES / PART_BYTES).unwrap()).unwrap();
        assert_eq!(first["nextPart"], 2);
        assert!(last["nextPart"].is_null());
        assert_eq!(first["sha256"], last["sha256"]);
        assert!(first["json"].as_str().unwrap().len() <= PART_BYTES + 3);
        assert!(last["json"].as_str().unwrap().ends_with(",\"archives\":[]}"));

        let mut pane = crate::wingman::Wingman::<()>::default();
        pane.composer.text = "y".repeat(256 * 1024 + 1);
        assert!(pane.project_snapshot().unwrap_err().contains("draft exceed"));
        assert!(part(pane.capture_current().unwrap(), 0).is_ok());
    }
}
