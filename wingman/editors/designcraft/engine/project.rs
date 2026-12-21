use crate::{DocState, Session};
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;

impl DocState {
    pub fn project_content_revision(&self) -> u64 {
        project::content_revision(self.revision, self.project_meta_revision)
    }
    pub(crate) fn preserve_project_chats(&mut self) -> bool {
        project::restore_chats(&mut self.doc, &self.saved_doc, &self.project_chats, |d| &d.extensions, |d| &mut d.extensions)
    }
}

impl Session {
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        let d = self.docs.iter().find(|d| d.identity_epoch.to_string() == key).ok_or("The document is closed.")?;
        Ok(d.doc.extensions.get(project::KEY).map(|v| (**v).clone()))
    }
    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        project::check_size(&value)?;
        let d = self.docs.iter_mut().find(|d| d.identity_epoch.to_string() == key).ok_or("The document is closed.")?;
        let content = d.project_content_revision();
        d.project_chats = Some((!value.is_null()).then(|| Arc::new(value)));
        if d.preserve_project_chats() {
            d.bump_revision();
            d.project_meta_revision = Some((d.revision, content));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use designcraft_doc::{Document, build::NewDocument};
    use serde_json::json;

    #[test]
    fn history_cannot_restore_removed_chats_into_a_new_document() {
        let mut s = Session::new();
        let mut doc = Document::new(&NewDocument::default());
        doc.extensions.insert(project::KEY.into(), Arc::new(json!({"draft":"Old chat"})));
        doc.extensions.insert("other".into(), Arc::new(json!("retained")));
        s.add_document(DocState::new(doc, None));
        let key = s.active().unwrap().identity_epoch.to_string();
        s.execute("frame.create", &json!({"rect":[72, 72, 200, 200]})).unwrap();
        s.set_project_conversations(&key, Value::Null).unwrap();
        s.execute("edit.history.newDocument", &json!({"index":0})).unwrap();
        let copy = s.active().unwrap();
        assert_ne!(copy.identity_epoch.to_string(), key);
        assert!(!copy.doc.extensions.contains_key(project::KEY));
        assert_eq!(copy.doc.extensions.get("other").map(Arc::as_ref), Some(&json!("retained")));
    }

    #[test]
    fn native_project_keeps_conversations_without_content_undo_steps() {
        let mut s = Session::new();
        s.add_document(DocState::new(Document::new(&NewDocument::default()), None));
        let original = s.active().unwrap().doc.clone();
        let key = s.active().unwrap().identity_epoch.to_string();
        let revision = s.active().unwrap().revision;
        let content = s.active().unwrap().project_content_revision();
        let _other = DocState::new(Document::new(&NewDocument::default()), None);
        let value = Arc::new(json!({"version":1,"draft":"Keep me"}));
        s.set_project_conversations(&key, (*value).clone()).unwrap();
        let d = s.active_mut().unwrap();
        assert!(d.revision > revision);
        assert_eq!(d.project_content_revision(), content);
        assert!(d.is_dirty() && d.history.undo.is_empty());
        d.doc = original;
        d.preserve_project_chats();
        assert_eq!(d.doc.extensions.get(project::KEY), Some(&value));
        let restored = designcraft_format::load(&designcraft_format::save(&d.doc).unwrap()).unwrap();
        assert_eq!(restored.extensions.get(project::KEY), Some(&value));
    }
}
