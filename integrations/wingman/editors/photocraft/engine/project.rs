use super::DocState;
use crate::Session;
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;

impl DocState {
    pub fn project_content_revision(&self) -> u64 {
        self.project_meta_revision.filter(|(native, _)| *native == self.revision).map_or(self.revision, |(_, content)| content)
    }
    pub(super) fn preserve_project_chats(&mut self) -> bool {
        let Some(value) = &self.project_chats else { return false };
        if self.inputs.doc.metadata.extensions.get(project::KEY) == value.as_ref() {
            return false;
        }
        let data = &mut Arc::make_mut(&mut self.inputs.doc).metadata.extensions;
        match value {
            Some(value) => {
                data.insert(project::KEY.into(), value.clone());
            }
            None => {
                data.remove(project::KEY);
            }
        }
        true
    }
}

impl Session {
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        let d = self.documents().iter().find(|d| d.doc.id.0.to_string() == key).ok_or("The image is closed.")?;
        d.doc
            .metadata
            .extensions
            .get(project::KEY)
            .map(|text| {
                if text.len() > project::MAX_BYTES {
                    return Err("The image project's conversations exceed the size limit.".into());
                }
                serde_json::from_str(text).map_err(|e| format!("Cannot read the image project's conversations: {e}"))
            })
            .transpose()
    }
    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        project::check_size(&value)?;
        let text = (!value.is_null()).then(|| serde_json::to_string(&value)).transpose().map_err(|e| e.to_string())?.map(Arc::new);
        let id = key.parse::<u64>().map_err(|e| e.to_string())?;
        let d = self.document_mut(photocraft_doc::DocId(id)).ok_or("The image is closed.")?;
        if d.doc.metadata.extensions.get(project::KEY) == text.as_ref() {
            return Ok(());
        }
        let content = d.project_content_revision();
        d.project_chats = Some(text);
        // Native view-only damage keeps pixel caches, while the project still needs a save.
        d.bump_view_revision(false);
        d.project_meta_revision = Some((d.revision, content));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use photocraft_color::{ColorMode, SampleType};
    use photocraft_doc::Document;

    #[test]
    fn native_project_keeps_chats_outside_pixel_history_and_image_text() {
        let mut s = Session::new();
        s.add_document(Document::new("Example", photocraft_geom::Size::new(2, 2), ColorMode::Rgb, SampleType::U8), None);
        let original = s.active().unwrap().doc.clone();
        let key = original.id.0.to_string();
        let content = s.active().unwrap().project_content_revision();
        let revision = s.active().unwrap().revision;
        let value = serde_json::json!({"version":1,"draft":"Draft λ"});
        let text = Arc::new(value.to_string());
        s.set_project_conversations(&key, value).unwrap();
        let d = s.active_mut().unwrap();
        assert_eq!(d.project_content_revision(), content);
        assert!(d.revision > revision);
        assert!(d.is_dirty() && d.history.past_len() == 0);
        *d.doc_mut() = original;
        d.bump_revision(false);
        assert_eq!(d.doc.metadata.extensions.get(project::KEY), Some(&text));
        assert!(d.doc.metadata.text.is_empty() && d.doc.metadata.xmp.is_none());
        let bytes = photocraft_format::save_to_bytes(&d.doc, &Default::default()).unwrap();
        let reopened = photocraft_format::load_from_bytes(&bytes).unwrap();
        assert_eq!(reopened.metadata.extensions.get(project::KEY), Some(&text));
    }
}
