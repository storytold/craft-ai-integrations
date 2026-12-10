use crate::{DocState, Session};
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;

fn read(doc: &deckcraft_model::Presentation) -> Result<Option<Value>, String> {
    Ok(doc.extensions.get(project::KEY).map(|v| (**v).clone()))
}

impl DocState {
    pub fn project_content_revision(&self) -> u64 {
        self.project_meta_revision.filter(|(native, _)| *native == self.revision).map_or(self.revision, |(_, content)| content)
    }
    pub(crate) fn preserve_project_chats(&mut self) {
        let Some(value) = &self.project_chats else { return };
        if self.doc.extensions.get(project::KEY) != value.as_ref() {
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
}

impl Session {
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        let d = self.docs.iter().find(|d| d.uid.to_string() == key).ok_or("The presentation is closed.")?;
        read(&d.doc)
    }

    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        // Validate before changing either the live document or its Undo-independent copy.
        project::check_size(&value)?;
        let value = (!value.is_null()).then(|| Arc::new(value));
        let d = self.docs.iter_mut().find(|d| d.uid.to_string() == key).ok_or("The presentation is closed.")?;
        let content = d.project_content_revision();
        let before = d.doc.clone();
        d.project_chats = Some(value);
        d.preserve_project_chats();
        if !Arc::ptr_eq(&before, &d.doc) {
            d.revision += 1;
            d.project_meta_revision = Some((d.revision, content));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saved_threads_survive_project_and_pptx_round_trips_and_content_undo() {
        let mut s = Session::new();
        crate::sample::open_sample(&mut s).unwrap();
        let key = s.active().unwrap().uid.to_string();
        let chat = json!({"version":1,"draft":"Not sent","archives":[]});
        s.execute("slide.new", &json!({})).unwrap();
        let steps = s.active().unwrap().history.undo.len();
        let content = s.active().unwrap().project_content_revision();
        let revision = s.active().unwrap().revision;
        s.set_project_conversations(&key, chat.clone()).unwrap();
        assert_eq!(s.active().unwrap().project_content_revision(), content);
        assert!(s.active().unwrap().revision > revision);
        assert_eq!(s.active().unwrap().history.undo.len(), steps);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.project_conversations(&key).unwrap(), Some(chat.clone()));
        let doc = &s.active().unwrap().doc;
        let native = deckcraft_format::load(&deckcraft_format::save(doc).unwrap()).unwrap();
        assert_eq!(read(&native).unwrap(), Some(chat.clone()));
        let pptx = deckcraft_pptx::import(&deckcraft_pptx::export(doc).unwrap()).unwrap();
        assert_eq!(read(&pptx).unwrap(), Some(chat));
    }
}
