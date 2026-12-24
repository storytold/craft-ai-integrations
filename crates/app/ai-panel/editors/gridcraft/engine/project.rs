use crate::{DocState, Session};
use craft_ai_agents::wingman::project_data as project;
use serde_json::Value;
use std::sync::Arc;

impl DocState {
    pub fn project_content_revision(&self) -> u64 {
        project::content_revision(self.revision, self.project_meta_revision)
    }
    pub(crate) fn preserve_project_chats(&mut self) -> bool {
        project::restore_chats(&mut self.wb, &self.saved, &self.project_chats, |d| &d.extensions, |d| &mut d.extensions)
    }
}

impl Session {
    pub fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        let d = self.docs.iter().find(|d| d.uid.to_string() == key).ok_or("The workbook is closed.")?;
        Ok(d.wb.extensions.get(project::KEY).map(|v| (**v).clone()))
    }
    pub fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        project::check_size(&value)?;
        let d = self.docs.iter_mut().find(|d| d.uid.to_string() == key).ok_or("The workbook is closed.")?;
        let content = d.project_content_revision();
        d.project_chats = Some((!value.is_null()).then(|| Arc::new(value)));
        if d.preserve_project_chats() {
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
    fn cell_undo_keeps_chats_and_json_keeps_their_data() {
        let mut s = Session::new();
        s.new_workbook();
        let key = s.active().unwrap().uid.to_string();
        s.execute("cell.set", json!({"cell":"A1","input":"Before"})).unwrap();
        let value = json!({"version":1,"draft":"Draft"});
        let depth = s.active().unwrap().undo.len();
        let content = s.active().unwrap().project_content_revision();
        let revision = s.active().unwrap().revision;
        s.set_project_conversations(&key, value.clone()).unwrap();
        assert_eq!(s.active().unwrap().project_content_revision(), content);
        assert!(s.active().unwrap().revision > revision);
        assert_eq!(s.active().unwrap().undo.len(), depth);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.project_conversations(&key).unwrap(), Some(value.clone()));
        let wb: gridcraft_model::Workbook = serde_json::from_slice(&serde_json::to_vec(&*s.active().unwrap().wb).unwrap()).unwrap();
        assert_eq!(wb.extensions.get(project::KEY).map(|v| &**v), Some(&value));
    }
}
