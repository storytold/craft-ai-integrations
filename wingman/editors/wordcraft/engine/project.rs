use super::Session;
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;
use wordcraft_doc::Document;

pub(super) struct Data {
    value: Option<Arc<Value>>,
    revision: (u64, u64),
}

fn read(doc: &Document) -> Result<Option<Value>, String> {
    Ok(doc.extensions.get(project::KEY).map(|v| (**v).clone()))
}

fn write(doc: &mut Document, value: Option<&Arc<Value>>) -> bool {
    if doc.extensions.get(project::KEY) == value {
        return false;
    }
    match value {
        Some(value) => {
            doc.extensions.insert(project::KEY.into(), value.clone());
        }
        None => {
            doc.extensions.remove(project::KEY);
        }
    }
    true
}

impl Session {
    pub fn project_content_revision(&self) -> u64 {
        self.project_chats
            .get(&self.document_id)
            .map(|data| data.revision)
            .filter(|(native, _)| *native == self.rev)
            .map_or(self.rev, |(_, content)| content)
    }
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        if self.document_id.to_string() == key {
            return read(&self.doc);
        }
        let doc = self.others.iter().find(|d| d.id().to_string() == key).ok_or("The document is closed.")?;
        read(&doc.doc)
    }

    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        project::check_size(&value)?;
        let value = (!value.is_null()).then(|| Arc::new(value));
        let id = key.parse::<u64>().map_err(|e| e.to_string())?;
        let revision = if self.document_id == id {
            let content = self.project_content_revision();
            if write(&mut self.doc, value.as_ref()) {
                self.dirty = true;
                self.rev = self.rev.wrapping_add(1);
            }
            (self.rev, content)
        } else {
            let doc = self.others.iter_mut().find(|d| d.id() == id).ok_or("The document is closed.")?;
            let content =
                self.project_chats.get(&id).map(|d| d.revision).filter(|(native, _)| *native == doc.rev).map_or(doc.rev, |(_, content)| content);
            if write(&mut doc.doc, value.as_ref()) {
                doc.dirty = true;
                doc.rev = doc.rev.wrapping_add(1);
            }
            (doc.rev, content)
        };
        self.project_chats.retain(|id, _| *id == self.document_id || self.others.iter().any(|d| d.id() == *id));
        self.project_chats.insert(id, Data { value, revision });
        Ok(())
    }

    pub(super) fn preserve_project_chats(&mut self) -> bool {
        if let Some(data) = self.project_chats.get(&self.document_id) {
            return write(&mut self.doc, data.value.as_ref());
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chats_round_trip_in_json_and_docx_and_are_not_undone_with_text() {
        let mut s = Session::new(Document::default());
        s.checkpoint("Text");
        let key = s.document_id().to_string();
        let value = json!({"version":1,"draft":"Review <this> & keep\nlines","archives":[]});
        let depth = s.undo_depth();
        let content = s.project_content_revision();
        let revision = s.rev();
        s.set_project_conversations(&key, value.clone()).unwrap();
        assert_eq!(s.project_content_revision(), content);
        assert!(s.rev() > revision);
        assert_eq!(s.undo_depth(), depth);
        assert!(s.undo());
        assert_eq!(s.project_conversations(&key).unwrap(), Some(value.clone()));
        let native: Document = serde_json::from_slice(&serde_json::to_vec(&s.doc).unwrap()).unwrap();
        assert_eq!(read(&native).unwrap(), Some(value.clone()));
        let docx = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(read(&docx).unwrap(), Some(value));
    }

    #[test]
    fn rolling_back_a_content_transaction_cannot_hide_an_unsaved_chat() {
        let mut s = Session::new(Document::default());
        let snapshot = s.edit_snapshot();
        let key = s.document_id().to_string();
        let value = json!({"version":1,"draft":"Still needs saving"});
        s.set_project_conversations(&key, value.clone()).unwrap();
        s.restore(snapshot);
        assert_eq!(s.project_conversations(&key).unwrap(), Some(value));
        assert!(s.dirty);
    }
}
