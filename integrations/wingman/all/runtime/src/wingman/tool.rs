use serde_json::{Value, json};

#[derive(Clone)]
pub struct Tool {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) parameters: Value,
    pub(super) writes: bool,
    pub(super) section: String,
}
impl Tool {
    pub fn new(name: &str, description: &str, parameters: Value, writes: bool) -> Self {
        Self { name: name.into(), description: description.into(), parameters, writes, section: if writes { "Edit" } else { "Inspect" }.into() }
    }
    pub fn section(mut self, name: &str) -> Self {
        self.section = name.into();
        self
    }
    /// Provider-facing function identifier.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether this tool requires edit access to the document.
    pub fn writes(&self) -> bool {
        self.writes
    }
    pub(super) fn schema(&self) -> Value {
        json!({"type":"function","function":{"name":self.name,"description":self.description,"parameters":self.parameters}})
    }
}
