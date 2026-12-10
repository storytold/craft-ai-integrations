use crate::Session;
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;

pub(crate) struct Data {
    instance: std::sync::Weak<()>,
    value: Option<Arc<Value>>,
    revision: Option<(u64, u64)>,
}

impl Session {
    pub fn project_content_revision(&self) -> u64 {
        self.project_chats
            .as_ref()
            .filter(|d| d.instance.ptr_eq(&Arc::downgrade(&self.project_instance)))
            .and_then(|d| d.revision)
            .filter(|(native, _)| *native == self.revision)
            .map_or(self.revision, |(_, content)| content)
    }
    pub fn project_conversation_key(&self) -> String {
        format!("{}:{:p}", self.document_epoch, Arc::as_ptr(&self.project_instance))
    }
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        if key != self.project_conversation_key() {
            return Err("The project has been replaced.".into());
        }
        Ok(self.project.extensions.get(project::KEY).map(|v| (**v).clone()))
    }
    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        if key != self.project_conversation_key() {
            return Err("The project has been replaced.".into());
        }
        project::check_size(&value)?;
        let value = (!value.is_null()).then(|| Arc::new(value));
        if self.project.extensions.get(project::KEY) == value.as_ref() {
            return Ok(());
        }
        let content = self.project_content_revision();
        self.project_chats = Some(Data { instance: Arc::downgrade(&self.project_instance), value, revision: None });
        self.bump();
        if let Some(data) = &mut self.project_chats {
            data.revision = Some((self.revision, content));
        }
        Ok(())
    }
    pub(crate) fn preserve_project_chats(&mut self) {
        let Some(Data { instance, value, .. }) = &self.project_chats else { return };
        if !instance.ptr_eq(&Arc::downgrade(&self.project_instance)) || self.project.extensions.get(project::KEY) == value.as_ref() {
            return;
        }
        let data = &mut Arc::make_mut(&mut self.project).extensions;
        match value {
            Some(value) => {
                data.insert(project::KEY.into(), value.clone());
            }
            None => {
                data.remove(project::KEY);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use filmcraft_project::Project;
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn chat_metadata_is_not_a_content_edit_or_an_undo_step_and_never_crosses_projects() {
        let mut s = Session::default();
        s.execute("file.newBin", json!({"name":"Bin"})).unwrap();
        let key = s.project_conversation_key();
        let content = s.project_content_revision();
        let revision = s.revision;
        let value = json!({"version":1,"draft":"Draft"});
        s.set_project_conversations(&key, value.clone()).unwrap();
        assert_eq!(s.project_content_revision(), content);
        assert!(s.revision > revision);
        s.undo().unwrap();
        assert_eq!(s.project_conversations(&key).unwrap(), Some(value));
        s.execute("file.newProject", json!({})).unwrap();
        assert!(s.project_conversations(&key).is_err());
        assert_eq!(s.project_conversations(&s.project_conversation_key()).unwrap(), None);
    }

    #[test]
    fn native_project_retains_private_extensions() {
        let mut project = Project::new("Example");
        let value = Arc::new(json!({"version":1,"draft":"Resume this conversation"}));
        project.extensions.insert(craft_ai_agents::wingman::project_data::KEY.into(), value.clone());
        let bytes = filmcraft_format::encode(&project, false);
        let reopened = filmcraft_format::decode(&bytes).unwrap();
        assert_eq!(reopened.project.extensions.get(craft_ai_agents::wingman::project_data::KEY), Some(&value));
    }
}
