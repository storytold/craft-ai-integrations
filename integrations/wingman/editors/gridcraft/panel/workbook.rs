//! Workbook capabilities of the desktop assistant. Only entries in this table can become
//! engine commands. Never infer permissions from a provider's tool label, command prefixes,
//! or the engine's `query` flag (some UI queries toggle a pane).

#[path = "workbook_analysis.rs"]
mod analysis;
#[path = "workbook_appearance.rs"]
mod appearance;
#[path = "workbook_buttons.rs"]
mod buttons;
#[path = "workbook_context.rs"]
mod context;
#[path = "workbook_data.rs"]
mod data;
#[path = "workbook_formula.rs"]
mod formula;
#[path = "workbook_layout.rs"]
mod layout;
#[path = "workbook_menu.rs"]
pub(super) mod menu;
#[path = "workbook_profile.rs"]
mod profile;
#[path = "workbook_ribbon.rs"]
pub(super) mod ribbon;
#[path = "workbook_search.rs"]
mod search;

use crate::SheetApp;
use gridcraft_engine::core::{CellRef, RangeRef};
use serde_json::{Value as Json, json};

pub(super) use context::{MENTIONS, mention};
pub(super) use search::Matcher;

const MAX_ARGS: usize = 64 * 1024;
const MAX_RESULT: usize = 32 * 1024;
const MAX_CELLS: u64 = 1024;
const PATTERN_CHARS: usize = 512;
#[path = "workbook_catalog.rs"]
mod catalog;
pub(super) use catalog::comment_transfer_params;
use catalog::{TOOLS, field, lookup, object, string, tools};

struct Tool {
    name: &'static str,
    help: &'static str,
    /// None is a strictly read-only inspection, not a dispatch through a model-supplied ID.
    command: Option<&'static str>,
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

pub(super) fn resolve_visual(app: &SheetApp, args: &Json) -> Result<super::vision::Resolved, String> {
    validate(&lookup("inspect_visual")?.params(), args, "args")?;
    let doc = app.session.active().ok_or("No open workbook.")?;
    let sh = context::sheet(doc, args)?;
    super::vision::resolve(app, doc, sh, args)
}

pub(super) fn inspect_visual(app: &SheetApp, args: &Json, ctx: &egui::Context) -> Result<super::vision::Pending, String> {
    super::vision::start(resolve_visual(app, args)?, ctx)
}

pub(super) fn schemas(allow_write: bool, ribbon: &ribbon::Ribbon, editor: bool) -> Vec<Json> {
    let mut out: Vec<_> = tools()
        .filter(|t| ribbon.includes(t.name) && (t.command.is_none() || allow_write && !editor))
        .map(|t| json!({"type":"function","function":{"name":t.name,"description":t.help,"parameters":t.params()}}))
        .collect();
    if editor && ribbon.includes("read_macro_draft") {
        out.extend(super::script_editor::schemas(allow_write));
    }
    out.push(json!({"type":"function","function":{"name":"change_tab","description":"Switch your tool menu, not the user's ribbon. Open a tab to see its groups. Optionally narrow it to one exact group. Home: format/move/fill. Insert: charts/pivots. Formulas: lint/dependencies. Data: filter/sort/split. Review: comments. Automate: native scripts. External: connected MCP.","parameters":ribbon::switch_schema()}}));
    if allow_write && !editor {
        out.push(json!({"type":"function","function":{"name":"apply_edits","description":"Apply 1–16 ordered spreadsheet actions with one user approval and one Undo. Use worksheet tool names and args from tabs opened this turn. No scripts, external tools, or nested plans. If a step fails, roll back the plan.","parameters":object(json!({"actions":field("actions")}),&["actions"])}}));
    }
    out
}

pub(super) fn is_write(name: &str) -> Result<bool, String> {
    if name == "change_tab" {
        return Ok(false);
    }
    if name == "apply_edits" {
        return Ok(true);
    }
    if let Some(write) = super::script_editor::is_write(name) {
        return Ok(write);
    }
    Ok(lookup(name)?.command.is_some())
}

// Validate the same small subset of JSON Schema we advertise. Providers may ignore schemas
// entirely. The engine accepts soft defaults for the ribbon; they are inappropriate for tools.
pub(super) fn valid_field(key: &str, value: &Json) -> bool {
    validate(&field(key), value, key).is_ok()
}

fn validate(spec: &Json, value: &Json, path: &str) -> Result<(), String> {
    let fail = || format!("Invalid {path}; expected {}", spec["type"]);
    let kind = spec["type"].as_str().or_else(|| {
        spec["type"].as_array()?.iter().filter_map(Json::as_str).find(|t| match *t {
            "boolean" => value.is_boolean(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.is_i64(),
            "null" => value.is_null(),
            "array" => value.is_array(),
            "object" => value.is_object(),
            _ => false,
        })
    });
    match kind {
        Some("object") => {
            let fields = value.as_object().ok_or_else(fail)?;
            if let Some(keys) = spec["required"].as_array() {
                for key in keys.iter().filter_map(Json::as_str) {
                    if !fields.contains_key(key) {
                        return Err(format!("Missing {path}.{key}"));
                    }
                }
            }
            if let Some(props) = spec["properties"].as_object() {
                for (k, v) in fields {
                    let child = props.get(k).ok_or_else(|| format!("Unknown property {path}.{k}"))?;
                    validate(child, v, &format!("{path}.{k}"))?;
                }
            }
        }
        Some("array") => {
            let items = value.as_array().ok_or_else(fail)?;
            if (items.len() as u64) < spec["minItems"].as_u64().unwrap_or(0) || items.len() as u64 > spec["maxItems"].as_u64().unwrap_or(MAX_CELLS) {
                return Err(format!("Invalid number of entries at {path}"));
            }
            for item in items {
                validate(&spec["items"], item, path)?;
            }
        }
        Some("string") => {
            let s = value.as_str().ok_or_else(fail)?;
            if s.chars().count() as u64 > spec["maxLength"].as_u64().unwrap_or(32767) {
                return Err(format!("{path} is too long"));
            }
            if spec["enum"].as_array().is_some_and(|allowed| !allowed.contains(value)) {
                return Err(format!("Unsupported value at {path}"));
            }
        }
        Some("boolean") if value.is_boolean() => {}
        Some("null") if value.is_null() => {}
        Some("integer")
            if value
                .as_i64()
                .is_some_and(|n| n >= spec["minimum"].as_i64().unwrap_or(0) && n <= spec["maximum"].as_i64().unwrap_or(i64::from(u32::MAX))) => {}
        Some("number")
            if value.as_f64().is_some_and(|n| {
                n.is_finite() && n >= spec["minimum"].as_f64().unwrap_or(f64::MIN) && n <= spec["maximum"].as_f64().unwrap_or(f64::MAX)
            }) => {}
        _ => return Err(fail()),
    }
    Ok(())
}

pub(super) fn execute(app: &mut SheetApp, name: &str, args: &Json, allow_write: bool) -> Result<Json, String> {
    execute_with_matcher(app, name, args, allow_write, &mut None)
}

pub(super) fn execute_with_matcher(
    app: &mut SheetApp,
    name: &str,
    args: &Json,
    allow_write: bool,
    matcher: &mut Option<Matcher>,
) -> Result<Json, String> {
    if is_write(name)? && !allow_write {
        return Err("This profile cannot change the workbook.".into());
    }
    if args.to_string().len() > MAX_ARGS {
        return Err("Arguments exceed 64 KiB; split the request.".into());
    }
    if super::script_editor::is_write(name).is_some() {
        return super::script_editor::execute(app, name, args, allow_write);
    }
    let tool = lookup(name)?;
    validate(&tool.params(), args, name)?;
    let resolved;
    let args = if tool.command.is_none() {
        resolved = ribbon::resolve_selection(app.session.active().ok_or("No open workbook")?, args)?;
        &*resolved
    } else {
        args
    };
    let result = if let Some(command) = tool.command {
        let d = app.session.active().ok_or("No open workbook")?;
        let p = write_args(d, tool, args)?;
        if name == "save_script" && args["replace"] != true {
            let scripts = app.run("automate.allScripts", json!({}))?;
            if scripts.as_array().is_some_and(|a| a.iter().any(|s| s["name"] == args["name"])) {
                return Err("That script already exists; replace must be explicit.".into());
            }
        }
        let (value, undo_label) = if name == "select_range" {
            super::history::transaction(app, "Wingman: Select range", |s| s.execute(command, p))?
        } else {
            super::history::edit(app, command, p)?
        };
        // Some commands return null or a potentially large report of auto-converted entries.
        // Never tell the model an already applied edit failed merely because its receipt is large.
        let receipt = json!({"applied":true,"undoLabel":undo_label,"result":value});
        if receipt.to_string().len() > MAX_RESULT { json!({"applied":true,"undoLabel":undo_label,"detailsOmitted":true}) } else { receipt }
    } else {
        match name {
            "grep" => search::grep_slice(app.session.active().ok_or("No open workbook")?, args, matcher)?,
            "formula_diagnostics" => {
                let mut query = args.clone();
                query["searchIn"] = json!("error");
                query["pattern"] = json!("#");
                if query.get("sheet").is_none() && query.get("scope").is_none() {
                    query["scope"] = json!("workbook");
                }
                search::grep_slice(app.session.active().ok_or("No open workbook")?, &query, matcher)?
            }
            "inspect_formula" => formula::query(app, args)?,
            "inspect_format" => appearance::inspect(app.session.active().ok_or("No open workbook")?, args)?,
            "profile_range" => profile::inspect(app.session.active().ok_or("No open workbook")?, args)?,
            "check_formula" | "recommend_charts" | "inspect_chart" => analysis::query(app, name, args)?,
            "inspect_table" | "inspect_rules" => buttons::read(app.session.active().ok_or("No open workbook")?, name, args)?,
            "inspect_layout" | "inspect_pivots" | "inspect_shapes" | "preview_goal_seek" => {
                let d = app.session.active().ok_or("No open workbook")?;
                layout::query(d, context::sheet(d, args)?, name, args)?
            }
            "find_commands" => menu::find(args)?,
            "find_functions" | "list_scripts" | "read_script" => script_or_function_page(app, name, args)?,
            _ => context::query(app, name, args)?,
        }
    };
    if result.to_string().len() > MAX_RESULT {
        return Err("Result exceeds 32 KiB. Read a smaller range or a single item.".into());
    }
    Ok(result)
}

fn script_or_function_page(app: &mut SheetApp, name: &str, args: &Json) -> Result<Json, String> {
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
    let visible_steps = Json::Array(steps.iter().map(script_step).collect());
    let revision = craft_ai_agents::wingman::arguments::snapshot_revision(&visible_steps);
    if args.get("revision").is_some_and(|r| r.as_str() != Some(&revision)) || ((offset > 0 || chars > 0) && args.get("revision").is_none()) {
        return Err("The script changed or its continuation has no revision. Read it again from offset 0.".into());
    }
    let mut page = context::page(
        steps.iter().enumerate().skip(offset).map(|(index, step)| {
            let mut step = script_step_page(step, index, if index == offset { chars } else { 0 });
            if let Some(next) = step.get_mut("continue") {
                next["revision"] = json!(revision);
            }
            step
        }),
        offset,
        if chars > 0 { 1 } else { 16 },
    );
    page["revision"] = revision.into();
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

fn write_args(d: &gridcraft_engine::DocState, t: &Tool, supplied: &Json) -> Result<Json, String> {
    let resolved = ribbon::resolve_selection(d, supplied)?;
    let args = &*resolved;
    let mut p = args.clone();
    let sh = context::sheet(d, args)?;
    if t.name == "select_range" {
        // Navigation still needs the write profile and a visible target. Native
        // selection.set decides whether a protected sheet permits this selection.
        args["range"].as_str().and_then(RangeRef::parse).ok_or("Specify one literal A1 range.")?;
        return Ok(p);
    }
    if d.read_only_source.is_some() {
        return Err("This workbook was opened read-only.".into());
    }
    // Cells and styles go through the corresponding protection-aware engine paths. The object
    // and comment commands assume the ribbon checked protection, so enforce it here as well.
    if sh.is_protected()
        && !matches!(
            t.name,
            "set_cell"
                | "set_values"
                | "format_range"
                | "set_fill"
                | "set_ink"
                | "set_borders"
                | "number_format"
                | "add_sheet"
                | "rename_sheet"
                | "size_rows"
                | "size_columns"
                | "sort_rows"
                | "filter_column"
                | "comments_to_column"
                | "clear_contents"
                | "fill_right"
                | "fill_down"
        )
    {
        return Err("The sheet is protected.".into());
    }
    if let Some(n) = args["name"].as_str()
        && n.trim().is_empty()
    {
        return Err("Name must not be blank.".into());
    }
    for key in ["cell", "at"] {
        if let Some(s) = args[key].as_str()
            && CellRef::parse(s).is_none()
        {
            return Err(format!("Invalid cell address in {key}"));
        }
    }
    if let Some(range) = args["range"].as_str() {
        match t.name {
            "filter_column" => {
                RangeRef::parse(range).ok_or("Specify one literal A1 range.")?;
            }
            "set_fill" | "set_ink" | "number_format" => {
                appearance::style_range(sh, args)?;
            }
            "format_range" | "set_borders" | "merge_cells" | "unmerge_cells" | "create_chart" | "clear_filter" | "reapply_filter"
            | "conditional_format" | "clear_format_rules" | "set_validation" | "clear_validation" | "remove_duplicates" => {} // Each native adapter validates its own work bound.
            _ => {
                limited_range(range)?;
            }
        }
    }
    match t.name {
        name if buttons::TOOLS.iter().any(|v| v.name == name) => buttons::prepare(d, sh, name, &mut p)?,
        name if layout::tools().iter().any(|v| v.name == name) => layout::prepare(d, sh, name, &mut p)?,
        "set_values" => matrix(args)?,
        "format_range" | "set_borders" | "merge_cells" | "unmerge_cells" => appearance::prepare(d, sh, t.name, &mut p)?,
        "number_format" => {
            if args.get("format").is_some() == args.get("code").is_some() || args["code"].as_str().is_some_and(|s| s.trim().is_empty()) {
                return Err("Specify exactly one ribbon format or nonempty custom number format code.".into());
            }
        }
        "drag_fill" => {
            let area = |k: &str| {
                args[k]
                    .as_str()
                    .and_then(RangeRef::parse)
                    .filter(|r| r.count() <= 100_000)
                    .ok_or("Specify source and target rectangles of at most 100,000 cells.")
            };
            let source = area("source")?;
            let target = area("target")?;
            if source.width() != target.width() && source.height() != target.height() {
                return Err("One drag fills one axis. Fill a row first, then drag that row down (these can share a plan).".into());
            }
            if source == target || !gridcraft_engine::fill::holds_source_in_corner(source, target) {
                return Err("The target must extend the source and contain it in a corner.".into());
            }
            if !d.wb.active().is_some_and(|a| a.uid == sh.uid) {
                return Err("Select a range on the requested sheet before dragging its handle.".into());
            }
            p = json!({"sheet":sh.name,"source":source.a1(),"target":target.a1(),"mode":args["fillMode"].as_str().unwrap_or("copy")});
        }
        "set_fill" | "set_ink" => {
            let color = args["color"].as_str().unwrap_or("");
            if !(color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit()))
                && color != if t.name == "set_fill" { "none" } else { "auto" }
            {
                return Err("Supply a #RRGGBB color, none (fill) or auto (ink).".into());
            }
        }
        "create_chart" => analysis::prepare_chart(d, sh, t.name, &mut p)?,
        "update_chart" => {
            if d.wb.active().map(|active| active.uid.get()) != Some(sh.uid.get()) {
                return Err("Chart updates apply only to the active sheet.".into());
            }
            if !t.optional.iter().any(|&k| args.get(k).is_some()) {
                return Err("Supply at least one chart property to change.".into());
            }
            analysis::prepare_chart(d, sh, t.name, &mut p)?;
        }
        "set_comment" | "set_note" | "reply_comment" | "resolve_comment" => prepare_comment(sh, t.name, &mut p)?,
        "save_script" => return script_steps_for(d, args),
        _ => data::prepare(d, sh, t.name, &mut p)?,
    }
    Ok(p)
}

fn matrix(args: &Json) -> Result<(), String> {
    let rows = args["values"].as_array().ok_or("Expected a rectangle of values")?;
    let cols = rows.first().and_then(Json::as_array).map_or(0, Vec::len);
    let r = limited_range(args["range"].as_str().ok_or("Missing destination range")?)?;
    if cols == 0 || rows.len().saturating_mul(cols) > MAX_CELLS as usize || rows.iter().any(|v| v.as_array().is_none_or(|v| v.len() != cols)) {
        return Err("Values must be a nonempty rectangular matrix of at most 1024 cells.".into());
    }
    if r.start.offset(rows.len() as i64 - 1, cols as i64 - 1).is_none()
        || !r.is_single() && (r.height() as usize != rows.len() || r.width() as usize != cols)
    {
        return Err("Matrix does not fit the destination; specify a top-left cell or its exact rectangle.".into());
    }
    Ok(())
}

fn prepare_comment(sh: &gridcraft_engine::model::Sheet, name: &str, p: &mut Json) -> Result<(), String> {
    let at = p["cell"].as_str().and_then(CellRef::parse).ok_or("Invalid comment cell")?;
    let existing = sh.comments.get(&at);
    if name == "reply_comment" || name == "resolve_comment" {
        if !existing.is_some_and(|c| c.threaded) {
            return Err("This cell has no threaded comment.".into());
        }
    } else if existing.is_some_and(|c| c.threaded != (name == "set_comment")) {
        return Err("Changing a note to a thread (or vice versa) would discard the existing discussion.".into());
    }
    if p.get("text").is_some_and(|v| v.as_str().is_none_or(|s| s.trim().is_empty())) {
        return Err("Comment text must not be blank.".into());
    }
    if existing.is_none() || name == "reply_comment" {
        p["author"] = json!("Wingman");
    }
    Ok(())
}

pub(super) fn script_steps(app: &SheetApp, args: &Json) -> Result<Json, String> {
    script_steps_for(app.session.active().ok_or("No open workbook")?, args)
}

fn script_steps_for(d: &gridcraft_engine::DocState, args: &Json) -> Result<Json, String> {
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

fn limited_range(s: &str) -> Result<RangeRef, String> {
    let r = RangeRef::parse(s).ok_or("Expected an A1 address or rectangular range")?;
    if r.count() > MAX_CELLS {
        return Err("Range exceeds 1024 cells; split it into rectangles.".into());
    }
    Ok(r)
}
