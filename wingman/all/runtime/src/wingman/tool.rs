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
    /// A single model tool may wrap many native commands. Verify each command's
    /// access independently of its section in the guide.
    pub fn check_native_index(expected: &std::collections::BTreeSet<(&str, &str)>, index: &str) -> Result<(), String> {
        let mut remaining = expected.clone();
        let mut seen = std::collections::BTreeSet::new();
        for row in index.lines().filter_map(|line| line.strip_prefix("| ")) {
            let mut columns = row.trim_end_matches(" |").split(" | ");
            let Some(access @ ("Read" | "Edit")) = columns.next() else { continue };
            for id in columns.nth(1).ok_or("Missing command IDs in the native command index")?.split(", ") {
                let id = id.trim_matches('`');
                if !seen.insert(id) {
                    return Err(format!("Repeated native command in guide: {id}"));
                }
                if !remaining.remove(&(access, id)) {
                    return Err(format!("Unknown native command or wrong access: {access} {id}"));
                }
            }
        }
        if let Some((access, id)) = remaining.first() {
            return Err(format!("Undocumented native command: {access} {id}"));
        }
        Ok(())
    }

    /// Check a host's command guide against the same tools offered to providers.
    /// Some editors publish command mappings rather than a Read/Edit column.
    pub fn check_index(tools: &[Self], index: &str, check_access: bool) -> Result<(), String> {
        use std::collections::BTreeMap;
        let mut entries = BTreeMap::new();
        for (name, entry) in index.lines().filter_map(|line| line.strip_prefix("| `")?.split_once("` | ")) {
            if entries.insert(name, entry).is_some() {
                return Err(format!("Duplicate command index entry: {name}"));
            }
        }
        for tool in tools {
            let name = tool.name();
            let entry = entries.remove(name).ok_or_else(|| format!("Undocumented or duplicate tool: {name}"))?;
            if check_access {
                let access = if tool.writes() { "Edit" } else { "Read" };
                if !entry.strip_prefix(access).is_some_and(|tail| tail.starts_with(" |") || tail.starts_with(" · ")) {
                    return Err(format!("Expected {access} for {name}"));
                }
            }
        }
        if let Some((name, _)) = entries.first_key_value() {
            return Err(format!("No tool registered for {name}"));
        }
        Ok(())
    }
    pub(super) fn into_schema(self) -> Value {
        function_schema(self.name, self.description, self.parameters)
    }
}

/// Native and MCP tools share one envelope. Move the parameter tree rather than
/// serializing each property into a second JSON object at every tool round.
pub(super) fn function_schema(name: String, description: String, parameters: Value) -> Value {
    let mut tool = json!({"type":"function","function":{}});
    let function = &mut tool["function"];
    function["name"] = Value::String(name);
    function["description"] = Value::String(description);
    function["parameters"] = parameters;
    tool
}

#[test]
fn native_index_requires_exact_access_and_no_shadow_entries() {
    let commands = std::collections::BTreeSet::from([("Read", "layer.list"), ("Edit", "layer.add")]);
    let valid = "| Read | Layers | `layer.list` |\n| Edit | Layers | `layer.add` |";
    assert!(Tool::check_native_index(&commands, valid).is_ok());
    assert!(Tool::check_native_index(&commands, &valid.replace("Edit", "Read")).is_err());
    assert!(Tool::check_native_index(&commands, &format!("{valid}\n{valid}")).is_err());
    assert!(Tool::check_native_index(&commands, "").is_err());
}
