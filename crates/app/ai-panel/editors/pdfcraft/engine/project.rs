use crate::{Document, Edit, EditError, Session};
use craft_ai_agents::wingman::project_data as project;
use pdfcraft_cos::{Dict, Object, Stream};
use serde_json::Value;
use std::borrow::Cow;
use std::sync::Arc;

const ENTRY: &[u8] = b"CraftWingmanConversations";
pub type Cleanup = fn(&str) -> Result<(), String>;

#[derive(Clone)]
pub(crate) struct Data {
    current: Option<Arc<Vec<u8>>>,
    saved: Option<Arc<Vec<u8>>>,
    force_save: bool,
    privacy_reset: bool,
    revision: Option<(u64, u64)>,
}

impl Data {
    pub(crate) fn cleared(privacy_reset: bool) -> Self {
        Self { current: None, saved: None, force_save: true, privacy_reset, revision: None }
    }
}

fn read(cos: &pdfcraft_cos::Document) -> Result<Option<Arc<Vec<u8>>>, String> {
    let root = cos.root().ok_or("The PDF has no catalog.")?;
    let catalog = cos.get(root);
    let catalog = catalog.as_dict().ok_or("The PDF catalog is not a dictionary.")?;
    let Some(value) = catalog.get(ENTRY) else { return Ok(None) };
    let value = cos.resolve(value);
    let Object::Stream(stream) = &*value else { return Err("The PDF's conversations are not a data stream.".into()) };
    stream.decoded_strict_within(project::MAX_BYTES).map(Arc::new).map(Some).map_err(|e| e.to_string())
}

impl Document {
    pub fn project_conversations_reset(&self) -> bool {
        self.project_chats.as_ref().is_some_and(|data| data.privacy_reset)
    }
    pub(crate) fn project_hidden_info(&self, which: &[crate::Hidden], mut counts: Vec<(crate::Hidden, usize)>) -> Vec<(crate::Hidden, usize)> {
        let present = self.project_chats.as_ref().map_or_else(
            || self.editor.as_ref().is_some_and(|e| e.cos.root().is_some_and(|r| e.cos.get(r).as_dict().is_some_and(|d| d.get(ENTRY).is_some()))),
            |data| data.current.is_some(),
        );
        if present {
            add_private_count(which, &mut counts);
        }
        counts
    }
    pub fn project_content_generation(&self) -> u64 {
        self.project_chats
            .as_ref()
            .and_then(|d| d.revision)
            .filter(|(native, _)| *native == self.generation)
            .map_or(self.generation, |(_, content)| content)
    }
    pub fn project_conversation_key(&self) -> String {
        format!("{}:{}", self.id.0, self.project_chat_epoch)
    }
    pub(crate) fn project_chats_dirty(&self) -> bool {
        self.project_chats.as_ref().is_some_and(|d| d.force_save || d.current != d.saved)
    }
    pub(crate) fn project_chat_cos<'a>(&self, cos: &'a pdfcraft_cos::Document) -> Result<Cow<'a, pdfcraft_cos::Document>, EditError> {
        let Some(data) = &self.project_chats else { return Ok(Cow::Borrowed(cos)) };
        if !data.force_save && read(cos).map_err(EditError::Write)? == data.current {
            return Ok(Cow::Borrowed(cos));
        }
        if self.is_signed() {
            return Err(EditError::Signed);
        }
        let mut copy = cos.clone();
        let root = copy.root().ok_or_else(|| EditError::Write("The PDF has no catalog.".into()))?;
        let catalog = copy.get(root);
        let mut catalog = catalog.as_dict().cloned().ok_or_else(|| EditError::Write("Invalid PDF catalog.".into()))?;
        match &data.current {
            Some(bytes) => {
                let mut dict = Dict::new();
                dict.set(b"Type".to_vec(), Object::name("CraftConversationData"));
                let stream = copy.add(Object::Stream(Stream::flate(dict, bytes)));
                catalog.set(ENTRY.to_vec(), stream);
            }
            None => {
                catalog.remove(ENTRY);
            }
        }
        copy.set(root, catalog);
        copy.require_full_save();
        Ok(Cow::Owned(copy))
    }
    pub(crate) fn project_chats_saved(&mut self) -> Result<(), EditError> {
        if let Some(data) = &mut self.project_chats {
            let cos = self.editor.as_ref().ok_or(EditError::NoDocument)?;
            data.saved = read(&cos.cos).map_err(EditError::Write)?;
            data.force_save = false;
        }
        Ok(())
    }
}

impl Session {
    /// Only the desktop owner may authorize adjacent-file access, never a caller-provided automation path.
    pub fn with_project_cleanup(mut self, cleanup: Cleanup) -> Self {
        self.project_cleanup = Some(cleanup);
        self
    }

    pub fn project_conversations_revoked(&self, key: &str) -> bool {
        key.split_once(':').is_some_and(|(id, _)| self.docs.iter().any(|doc| doc.id.0.to_string() == id && doc.project_conversation_key() != key))
    }
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        let doc = self.docs.iter().find(|d| d.project_conversation_key() == key).ok_or("The PDF is closed or replaced.")?;
        let bytes = match &doc.project_chats {
            Some(data) => data.current.clone(),
            None => doc.editor.as_ref().map(|editor| read(&editor.cos)).transpose()?.flatten(),
        };
        bytes.map(|b| serde_json::from_slice(&b).map_err(|e| format!("Cannot read the PDF's conversations: {e}"))).transpose()
    }
    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        project::check_size(&value)?;
        let doc = self.docs.iter_mut().find(|d| d.project_conversation_key() == key).ok_or("The PDF is closed or replaced.")?;
        if doc.is_signed() {
            return Err("This PDF is signed. Save conversations in an unsigned editable copy.".into());
        }
        if let Some(reason) = &doc.read_only_reason {
            return Err(format!("Conversations cannot be saved in this read-only PDF: {reason}"));
        }
        let editor = doc.editor.as_ref().ok_or("The PDF cannot be edited.")?;
        if let Some(p) = editor.cos.permissions() {
            crate::edit::check_permission(&Edit::SetInfo { key: "Wingman".into(), value: String::new() }, &p).map_err(|e| e.to_string())?;
        }
        let current = (!value.is_null()).then(|| serde_json::to_vec(&value)).transpose().map_err(|e| e.to_string())?.map(Arc::new);
        let clearing = current.is_none();
        let previous = match &doc.project_chats {
            Some(data) => data.current.clone(),
            None if clearing => None,
            None => read(&editor.cos)?,
        };
        let has_stored_entry = editor.cos.root().is_some_and(|root| editor.cos.get(root).as_dict().is_some_and(|d| d.get(ENTRY).is_some()));
        if previous == current && !(clearing && has_stored_entry) {
            return Ok(());
        }
        let saved = match &doc.project_chats {
            Some(data) => data.saved.clone(),
            None if clearing => None,
            None => read(&editor.cos)?,
        };
        let content = doc.project_content_generation();
        doc.dirty = true;
        doc.generation += 1;
        // A replacement may remove a single thread or edit private text. Incremental PDFs
        // retain old stream bytes even when the catalog points at the replacement.
        doc.project_chats = Some(Data { current, saved, force_save: true, privacy_reset: false, revision: Some((doc.generation, content)) });
        Ok(())
    }
}

pub(crate) fn scrubs_conversations(edit: &Edit) -> bool {
    match edit {
        Edit::Sanitize | Edit::ApplyRedactions { .. } => true,
        Edit::RemoveHidden { which } => which.iter().any(|h| matches!(h, crate::Hidden::Metadata | crate::Hidden::PrivateData)),
        Edit::Batch { edits, .. } => edits.iter().any(scrubs_conversations),
        _ => false,
    }
}

pub(crate) fn scrub_cos(cos: &mut pdfcraft_cos::Document, edit: &Edit) -> bool {
    if !scrubs_conversations(edit) {
        return false;
    }
    if let Some(root) = cos.root() {
        let object = cos.get(root);
        if let Some(mut catalog) = object.as_dict().cloned()
            && catalog.remove(ENTRY).is_some()
        {
            cos.set(root, catalog);
            cos.require_full_save();
            cos.note_repair("Saved Wingman conversations were removed with private document information.".into());
            return true;
        }
    }
    false
}

fn add_private_count(which: &[crate::Hidden], counts: &mut Vec<(crate::Hidden, usize)>) {
    let category = if which.contains(&crate::Hidden::PrivateData) {
        crate::Hidden::PrivateData
    } else if which.contains(&crate::Hidden::Metadata) {
        crate::Hidden::Metadata
    } else {
        return;
    };
    if let Some((_, n)) = counts.iter_mut().find(|(h, _)| *h == category) {
        *n += 1;
    } else {
        counts.push((category, 1));
    }
}

pub(crate) fn discard_conversations(cos: &mut pdfcraft_cos::Document, which: &[crate::Hidden], counts: &mut Vec<(crate::Hidden, usize)>) {
    if scrub_cos(cos, &Edit::RemoveHidden { which: which.to_vec() }) {
        add_private_count(which, counts);
    }
}

pub(crate) fn remove_hidden(cos: &mut pdfcraft_cos::Document, which: &[crate::Hidden]) -> Result<Vec<(crate::Hidden, usize)>, EditError> {
    let result = pdfcraft_redact::sanitize::remove_hidden(cos, which);
    let mut counts = match result {
        Ok(counts) => counts,
        Err(pdfcraft_redact::RedactError::NothingToApply) => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    discard_conversations(cos, which, &mut counts);
    if counts.is_empty() {
        return Err(pdfcraft_redact::RedactError::NothingToApply.into());
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replacing_or_explicitly_deleting_malformed_history_requires_a_full_save() {
        let mut s = Session::default();
        let id = s.open("Fixture.pdf", None, Arc::new(crate::tests::fixture(1)), None).unwrap();
        let key = s.get(id).unwrap().project_conversation_key();
        s.set_project_conversations(&key, json!({"draft":"Private old text"})).unwrap();
        let bytes = s.save_bytes(id).unwrap();
        s.mark_saved(id, bytes, None).unwrap();
        s.set_project_conversations(&key, json!({"draft":"Replacement"})).unwrap();
        let doc = s.get(id).unwrap();
        assert!(doc.project_chat_cos(&doc.editor.as_ref().unwrap().cos).unwrap().full_save_required());
        let doc = s.docs.iter_mut().find(|d| d.id == id).unwrap();
        doc.project_chats = None;
        let cos = &mut doc.editor.as_mut().unwrap().cos;
        let root = cos.root().unwrap();
        let mut catalog = cos.get(root).as_dict().cloned().unwrap();
        catalog.set(ENTRY.to_vec(), Object::name("MalformedOptionalMetadata"));
        cos.set(root, catalog);
        assert!(s.project_conversations(&key).is_err());
        s.set_project_conversations(&key, Value::Null).unwrap();
        let doc = s.get(id).unwrap();
        let clean = doc.project_chat_cos(&doc.editor.as_ref().unwrap().cos).unwrap();
        assert!(clean.full_save_required());
        assert!(clean.get(clean.root().unwrap()).as_dict().unwrap().get(ENTRY).is_none());
    }
    #[test]
    fn optimized_copies_keep_chats_unless_private_data_is_explicitly_discarded() {
        let mut s = Session::default();
        let id = s.open("Example.pdf", None, Arc::new(crate::tests::fixture(1)), None).unwrap();
        let key = s.get(id).unwrap().project_conversation_key();
        let value = json!({"version":1,"draft":"Unsent draft"});
        s.set_project_conversations(&key, value.clone()).unwrap();
        assert!(s.get(id).unwrap().hidden_info_of(&[crate::Hidden::PrivateData]).iter().any(|(_, n)| *n > 0));
        let (copy, _) = s.optimized_bytes(id, &Default::default(), &[]).unwrap();
        let reopened = s.open("Copy.pdf", None, copy, None).unwrap();
        assert_eq!(s.project_conversations(&s.get(reopened).unwrap().project_conversation_key()).unwrap(), Some(value));
        let (clean, report) = s.optimized_bytes(id, &Default::default(), &[crate::Hidden::PrivateData]).unwrap();
        assert!(report.discarded.iter().any(|(h, n)| *h == crate::Hidden::PrivateData && *n > 0));
        let reopened = s.open("Clean.pdf", None, clean, None).unwrap();
        assert_eq!(s.project_conversations(&s.get(reopened).unwrap().project_conversation_key()).unwrap(), None);
        s.apply(id, Edit::RemoveHidden { which: vec![crate::Hidden::PrivateData] }).unwrap();
        assert_eq!(s.project_conversations(&s.get(id).unwrap().project_conversation_key()).unwrap(), None);
    }

    #[test]
    fn chats_do_not_invalidate_an_edit_already_running_on_a_worker() {
        let mut s = Session::default();
        let id = s.open("Example.pdf", None, Arc::new(crate::tests::fixture(1)), None).unwrap();
        let mut begun = s.begin_edit(id, Edit::SetInfo { key: "Title".into(), value: "Edited".into() }).unwrap().unwrap();
        let key = s.get(id).unwrap().project_conversation_key();
        let value = json!({"version":1,"draft":"New chat while a form script works"});
        s.set_project_conversations(&key, value.clone()).unwrap();
        let result = crate::edit::run_edit(&mut begun.next, &begun.edit, &mut begun.cx);
        s.finish_edit(id, begun, result).unwrap();
        assert_eq!(s.project_conversations(&key).unwrap(), Some(value));
    }

    #[test]
    fn save_and_recovery_embed_conversations_without_running_or_undoing_them() {
        let mut s = Session::default();
        let id = s.open("Example.pdf", None, Arc::new(crate::tests::fixture(1)), None).unwrap();
        s.apply(id, Edit::SetInfo { key: "Title".into(), value: "Document edit".into() }).unwrap();
        let undo_depth = s.get(id).unwrap().editor.as_ref().unwrap().undo.len();
        let value = json!({"version":1,"draft":"Draft λ","archives":[]});
        let content = s.get(id).unwrap().project_content_generation();
        s.set_project_conversations(&s.get(id).unwrap().project_conversation_key(), value.clone()).unwrap();
        assert_eq!(s.get(id).unwrap().project_content_generation(), content);
        assert!(s.get(id).unwrap().dirty);
        assert_eq!(s.get(id).unwrap().editor.as_ref().unwrap().undo.len(), undo_depth);
        let recovery = s.recovery_snapshot(id).unwrap();
        let bytes = s.save_bytes(id).unwrap();
        s.mark_saved(id, bytes.clone(), None).unwrap();
        assert!(!s.get(id).unwrap().dirty);
        s.undo(id).unwrap();
        let recovery_after_undo = s.recovery_snapshot(id).unwrap();
        for bytes in [bytes, recovery.bytes, recovery_after_undo.bytes] {
            let reopened = s.open("Reopened.pdf", None, bytes, None).unwrap();
            assert_eq!(s.project_conversations(&s.get(reopened).unwrap().project_conversation_key()).unwrap(), Some(value.clone()));
        }
    }

    #[test]
    fn ordinary_reload_and_revert_are_not_conversation_privacy_resets() {
        let mut s = Session::default();
        let id = s.open("Example.pdf", None, Arc::new(crate::tests::fixture(1)), None).unwrap();
        let before = s.get(id).unwrap().project_conversation_key();
        s.apply(id, Edit::SetInfo { key: "Title".into(), value: "Changed".into() }).unwrap();
        s.revert(id).unwrap();
        assert_eq!(s.get(id).unwrap().project_conversation_key(), before);
        assert!(!s.project_conversations_revoked(&before));
        assert!(!s.get(id).unwrap().project_conversations_reset());
        let bytes = s.save_bytes(id).unwrap();
        s.reload(id, bytes).unwrap();
        assert!(!s.get(id).unwrap().project_conversations_reset());
        assert_eq!(s.get(id).unwrap().project_conversation_key(), before);
        assert!(!s.project_conversations_revoked(&before));
    }

    #[test]
    fn privacy_edit_requires_desktop_cleanup_before_save_or_reload() {
        let mut s = Session::new().with_project_cleanup(|_| Err("session locked".into()));
        let id = s.open("Example.pdf", Some("Example.pdf".into()), Arc::new(crate::tests::fixture(1)), None).unwrap();
        s.apply(id, Edit::SetInfo { key: "Title".into(), value: "Redo me".into() }).unwrap();
        s.undo(id).unwrap();
        assert!(s.get(id).unwrap().can_redo().is_some());
        let key = s.get(id).unwrap().project_conversation_key();
        let chat = json!({"version":1,"draft":"Private conversation"});
        s.set_project_conversations(&key, chat.clone()).unwrap();
        assert!(matches!(s.apply(id, Edit::Sanitize), Err(EditError::Write(reason)) if reason == "session locked"));
        assert_eq!(s.project_conversations(&key).unwrap(), Some(chat));
        assert!(s.get(id).unwrap().can_redo().is_some());
        s = s.with_project_cleanup(|path| {
            assert_eq!(path, "Example.pdf");
            Ok(())
        });
        s.apply(id, Edit::Sanitize).unwrap();
        assert!(!s.get(id).unwrap().project_conversations_reset());
        let bytes = s.save_bytes(id).unwrap();
        s.mark_saved(id, bytes.clone(), None).unwrap();
        s.reload(id, bytes).unwrap();
        assert!(s.project_conversations_revoked(&key));
        assert_eq!(s.project_conversations(&s.get(id).unwrap().project_conversation_key()).unwrap(), None);
    }

    #[test]
    fn privacy_cleanup_cannot_resurrect_chats_on_save_or_undo() {
        let mut s = Session::default();
        let id = s.open("Example.pdf", None, Arc::new(crate::tests::fixture(1)), None).unwrap();
        let old_key = s.get(id).unwrap().project_conversation_key();
        s.set_project_conversations(&old_key, json!({"version":1,"draft":"Private conversation"})).unwrap();
        let saved = s.save_bytes(id).unwrap();
        s.mark_saved(id, saved, None).unwrap();
        s.apply(id, Edit::Sanitize).unwrap();
        assert!(s.get(id).unwrap().project_conversations_reset());
        let key = s.get(id).unwrap().project_conversation_key();
        assert_ne!(key, old_key);
        assert!(s.project_conversations_revoked(&old_key));
        assert!(!s.project_conversations_revoked(&key));
        assert!(s.project_conversations(&old_key).is_err());
        assert_eq!(s.project_conversations(&key).unwrap(), None);
        s.undo(id).unwrap();
        assert_eq!(s.project_conversations(&key).unwrap(), None);
        let bytes = s.save_bytes(id).unwrap();
        let reopened = s.open("Clean.pdf", None, bytes, None).unwrap();
        assert_eq!(s.project_conversations(&s.get(reopened).unwrap().project_conversation_key()).unwrap(), None);
    }
}
