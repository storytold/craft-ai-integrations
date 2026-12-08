use crate::{DocState, Session};
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;

impl DocState {
    pub fn project_content_revision(&self) -> u64 {
        self.project_meta_revision.filter(|(native, _)| *native == self.revision).map_or(self.revision, |(_, content)| content)
    }
    pub(crate) fn preserve_project_chats(&mut self) {
        let Some(value) = &self.project_chats else { return };
        if self.doc.extensions.get(project::KEY) == value.as_ref() {
            return;
        }
        let data = &mut Arc::make_mut(&mut self.doc).extensions;
        match value {
            Some(value) => {
                data.insert(project::KEY.into(), value.clone());
            }
            None => {
                data.remove(project::KEY);
            }
        }
        if self.doc == self.saved_doc {
            self.doc = self.saved_doc.clone();
        }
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
        let before = d.doc.clone();
        d.project_chats = Some((!value.is_null()).then(|| Arc::new(value)));
        d.preserve_project_chats();
        if !Arc::ptr_eq(&before, &d.doc) {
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
