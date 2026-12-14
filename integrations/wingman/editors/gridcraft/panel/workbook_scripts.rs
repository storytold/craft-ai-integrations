use super::*;

struct VisibleSteps<'a>(&'a [Json]);
impl serde::Serialize for VisibleSteps<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq as _;
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for step in self.0 {
            sequence.serialize_element(&script_step(step))?;
        }
        sequence.end()
    }
}

pub(super) fn script_or_function_page(app: &mut SheetApp, name: &str, args: &Json) -> Result<Json, String> {
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let command = match name {
        "read_script" => "automate.getScript",
        "list_scripts" => "automate.allScripts",
        _ => "formulas.functions",
    };
    let result = app.run(command, args.clone())?;
    if name == "read_script" {
        return script_page(&result, args);
    }
    Ok(context::page(result.as_array().ok_or("Expected list")?.iter().skip(offset).cloned(), offset, 32))
}

fn script_page(result: &Json, args: &Json) -> Result<Json, String> {
    let steps = result["commands"].as_array().ok_or("Invalid native script")?;
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let chars = args["argumentOffset"].as_u64().unwrap_or(0) as usize;
    let revision = craft_ai_agents::wingman::arguments::snapshot_revision(&VisibleSteps(steps))?;
    if args.get("revision").is_some_and(|r| r.as_str() != Some(&revision)) || ((offset > 0 || chars > 0) && args.get("revision").is_none()) {
        return Err("The script changed or its continuation has no revision. Read it again from offset 0.".into());
    }
    let mut page = context::page(
        steps.iter().enumerate().skip(offset).map(|(index, step)| {
            let mut step = script_step_page(step, index, if index == offset { chars } else { 0 });
            if let Some(next) = step.get_mut("continue") {
                next["revision"] = json!(revision);
                next["name"] = args["name"].clone();
            }
            step
        }),
        offset,
        if chars > 0 { 1 } else { 16 },
    );
    page["revision"] = revision.into();
    page["name"] = args["name"].clone();
    if let Some(items) = page["items"].as_array_mut()
        && let Some((index, next)) = items.iter().enumerate().find_map(|(index, item)| item.get("continue").map(|next| (index, next.clone())))
    {
        items.truncate(index + 1);
        page["nextOffset"] = next["offset"].clone();
        page["continue"] = next;
    }
    Ok(page)
}

fn script_step(step: &Json) -> Json {
    let id = step["command"].as_str().unwrap_or("");
    // Project only writable fields: arbitrary native steps can contain passwords or private paths.
    let Some(tool) = TOOLS.iter().find(|t| t.command == Some(id) && t.name != "save_script" && !data::translates(t.name)) else {
        return json!({"command":context::clip(id,128),"parametersOmitted":true});
    };
    let mut p = serde_json::Map::new();
    for &key in tool.required.iter().chain(tool.optional) {
        let stored = if tool.name == "set_borders" && key == "lineStyle" { "style" } else { key };
        if let Some(v) = step["params"].get(stored)
            && valid_field(key, v)
        {
            p.insert(key.to_owned(), v.clone());
        }
    }
    let mut out = json!({"command":id,"tool":tool.name});
    if step["params"].as_object().is_none_or(|raw| p.len() != raw.len()) {
        out["parametersOmitted"] = true.into();
    }
    out["args"] = Json::Object(p);
    out
}

fn script_step_page(step: &Json, index: usize, chars: usize) -> Json {
    let mut out = script_step(step);
    let Some(args) = out.as_object_mut().and_then(|o| o.remove("args")) else { return out };
    let text = args.to_string();
    if chars == 0 && text.len() <= 16 * 1024 {
        out["args"] = args;
    } else {
        let mut rest = text.chars().skip(chars);
        let part: String = rest.by_ref().take(2048).collect();
        if rest.next().is_some() {
            out["continue"] = json!({"offset":index,"argumentOffset":chars+part.chars().count()});
        }
        out["argumentOffset"] = chars.into();
        out["argsJsonChunk"] = part.into();
    }
    out
}

#[cfg(test)]
#[path = "workbook_scripts_tests.rs"]
mod scripts_tests;

pub(super) fn script_steps_for(d: &gridcraft_engine::DocState, args: &Json) -> Result<Json, String> {
    validate(&field("steps"), &args["steps"], "steps")?;
    let mut commands = Vec::new();
    for step in args["steps"].as_array().ok_or("Expected script steps")? {
        let tool = lookup(step["tool"].as_str().ok_or("Expected tool name")?)?;
        // When the user later runs this script outside Wingman, every saved command
        // must still honor its explicit sheet and recheck protection in the engine.
        if !matches!(tool.name, "set_cell" | "set_values" | "format_range" | "set_fill" | "set_ink" | "comments_to_column") {
            return Err("Only sheet-qualified cell, matrix, style and comment transfer steps can be stored by Wingman.".into());
        }
        let id = tool.command.ok_or("Only editable tools can be saved as script steps")?;
        validate(&tool.params(), &step["args"], tool.name)?;
        commands.push(json!({"command":id, "params":write_args(d, tool, &step["args"])?}));
    }
    Ok(json!({"name":args["name"],"commands":commands}))
}
