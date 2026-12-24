//! Declarative workbook capabilities and their provider-facing parameter schemas.
use super::{MAX_CELLS, PATTERN_CHARS, Tool, appearance, buttons, layout, ribbon};
use serde_json::{Value as Json, json};

const CHARTS: &[&str] = &[
    "column",
    "bar",
    "line",
    "pie",
    "doughnut",
    "area",
    "scatter",
    "bubble",
    "radar",
    "combo",
    "histogram",
    "waterfall",
    "funnel",
    "treemap",
    "sunburst",
    "boxWhisker",
    "stock",
];

macro_rules! tool {
    ($name:literal, $help:literal, $cmd:expr, [$($r:literal),*], [$($o:literal),*]) => {
        Tool { name: $name, help: $help, command: $cmd, required: &[$($r),*], optional: &[$($o),*] }
    };
}

const COMMENTS_TO_COLUMN: Tool = tool!(
    "comments_to_column",
    "Extract full notes and comment threads as literal text. By default rows stay aligned; destinationStartRow maps startRow (default 1) to a different starting row, preserving gaps. Copy keeps originals (default); use move only when asked to remove them. Optional headerText is centered (headerRow defaults to 1). Rejects occupied destinations rather than overwriting. One undo step; do not reconstruct text from inspection previews.",
    Some("review.commentsToColumn"),
    ["sheet", "sourceColumn", "destinationColumn"],
    ["mode", "startRow", "endRow", "destinationStartRow", "headerText", "headerRow"]
);

pub(in crate::wingman) fn comment_transfer_params() -> Json {
    COMMENTS_TO_COLUMN.params()
}

pub(super) const TOOLS: &[Tool] = &[
    tool!(
        "inspect_visual",
        "Send a picture or a native rendered chart to the vision model. Omit arguments for the selected floating picture/chart or single in-cell picture. Or choose a chart on a visible sheet by numeric chart ID or exact chartTitle; use list_objects kind charts to find it. One visual per request. Never reads files or captures the screen.",
        None,
        [],
        ["chart", "chartTitle", "sheet"]
    ),
    tool!(
        "profile_range",
        "Count stored/cached types per column (including blanks, formula errors and numeric-looking text), with example cell addresses and row pagination. Does not recalculate or change data.",
        None,
        ["range"],
        ["sheet", "offset"]
    ),
    tool!(
        "select_range",
        "Select a visible rectangle in the actual grid. Following edits on the same sheet may use @selection as their range or fill source. Selection by itself is navigation.",
        Some("selection.set"),
        ["sheet", "range"],
        []
    ),
    tool!(
        "number_format",
        "Apply a Home number format such as Currency or Percentage to a range. Supply either a ribbon format or a custom code.",
        Some("home.numberFormat"),
        ["sheet", "range"],
        ["format", "code"]
    ),
    tool!(
        "drag_fill",
        "Drag the native fill handle along one axis. target includes the source (or @selection) plus new rows or columns. To fill a block from one cell, fill across then down. Copy mode shifts relative formula references; $ anchors stay fixed.",
        Some("edit.autoFill"),
        ["sheet", "source", "target"],
        ["fillMode"]
    ),
    tool!(
        "transfer_range",
        "Copy, move, or transpose a worksheet block to at. Copies normally adjust relative references; use keepReferences to copy cell and validation formulas verbatim, even when transposing. Whole columns or rows trim to their occupied span. Overwrite must be explicit.",
        Some("range.transfer"),
        ["sheet", "source", "at"],
        ["destinationSheet", "operation", "overwrite", "keepReferences"]
    ),
    tool!(
        "reshape_delimited",
        "Split delimited text locally into literal fields. rows: one output row per input cell; columns: one column per cell; row: flatten all fields into one row.",
        Some("range.reshapeDelimited"),
        ["sheet", "source", "at", "delimiter"],
        ["destinationSheet", "layout", "overwrite"]
    ),
    tool!(
        "set_borders",
        "Apply a native border preset, optionally with a line style and RGB color.",
        Some("home.borders"),
        ["sheet", "range", "preset"],
        ["lineStyle", "color"]
    ),
    tool!("merge_cells", "Merge a rectangle without discarding occupied cells.", Some("home.mergeCells"), ["sheet", "range"], []),
    tool!("unmerge_cells", "Unmerge whole merged areas, keeping contents at their anchors.", Some("home.unmergeCells"), ["sheet", "range"], []),
    tool!("inspect_format", "Inspect actual range styles, borders, fills, alignment and merges.", None, ["range"], ["sheet", "offset"]),
    tool!("recommend_charts", "Rank native chart types suitable for the range.", None, ["sheet", "range"], []),
    tool!("inspect_chart", "Read back chart settings and series by chart ID.", None, ["sheet", "chart"], ["offset"]),
    tool!("workbook_info", "Inspect visible sheets and the active selection; no local file paths.", None, [], ["offset"]),
    tool!(
        "grep",
        "Find matching cells without knowing addresses. Search all visible sheets by default, or pass sheet/scope=sheet to narrow it. Literal substring by default; regex=true enables regex. Use searchIn=value for cell text, formula for expressions, comment for notes/threads. Do not enumerate cells. Continue with identical filters and nextCursor; null ends the search. Report skippedOversizeFields if nonzero.",
        None,
        ["pattern"],
        ["sheet", "scope", "range", "searchIn", "regex", "caseSensitive", "limit", "cursor"]
    ),
    tool!(
        "inspect_formula",
        "Explain a cell using its value, formula and direct static precedents or dependents. Ranges stay ranges; honor the reported index state, truncation and dynamic references. Use page.nextOffset for subsequent pages.",
        None,
        ["cell"],
        ["sheet", "direction", "offset"]
    ),
    tool!(
        "formula_diagnostics",
        "Find cached spreadsheet errors such as #REF! across visible sheets or within a worksheet/range. Text that only looks like an error is excluded. This does not recalculate. Use nextCursor for further pages and inspect_formula on a reported address.",
        None,
        [],
        ["sheet", "scope", "range", "limit", "cursor"]
    ),
    tool!(
        "check_formula",
        "Lint a proposed =formula before editing: native parser, function signatures and worksheet context. Does not evaluate or write a cell. Optionally give its intended sheet and cell.",
        None,
        ["formula"],
        ["sheet", "cell"]
    ),
    tool!(
        "read_range",
        "Read values and formulas in an explicit A1 range. Continue at nextOffset for large results.",
        None,
        ["range"],
        ["sheet", "offset"]
    ),
    tool!(
        "inspect_cell",
        "Inspect a known address for its value, formula, style and comment thread. For an unknown address or to locate text, use grep instead of trying individual cells. Truncation flags mark incomplete comment previews.",
        None,
        ["cell"],
        ["sheet"]
    ),
    tool!(
        "list_objects",
        "Find charts by title or ID, tables or defined names by name (optional literal search). For comments, list by column, e.g. AB, or use grep to search their text. Pass page.nextOffset with the same filter; null means finished.",
        None,
        ["kind"],
        ["sheet", "column", "search", "offset"]
    ),
    tool!(
        "find_commands",
        "Look up GridCraft commands, ribbon paths and parameter hints. Documentation only; a listed command is not permission to run it.",
        None,
        [],
        ["search", "section", "group", "offset"]
    ),
    tool!("find_functions", "Find supported spreadsheet formulas, signatures and descriptions by name or keyword.", None, ["search"], ["offset"]),
    tool!("list_scripts", "List workbook-native Automate scripts and imported VBA project metadata, without execution.", None, [], ["offset"]),
    tool!(
        "read_script",
        "Read native Automate steps. Only safe arguments are exposed. If continue is present, pass its complete arguments (including revision and argumentOffset); concatenate argsJsonChunk pages. Otherwise pass nextOffset with revision. Offsets count Unicode characters. Restart if the script changed.",
        None,
        ["name"],
        ["offset", "argumentOffset", "revision"]
    ),
    tool!(
        "set_cell",
        "Set one cell as typed. An initial = writes a formula. An empty input explicitly clears the cell.",
        Some("cell.set"),
        ["sheet", "cell", "input"],
        []
    ),
    tool!(
        "set_values",
        "Write a rectangular matrix at a top-left A1 address, as one undo step. Strings starting with = are formulas. Set parse=false for literal non-formula strings.",
        Some("range.setValues"),
        ["sheet", "range", "values"],
        ["parse"]
    ),
    tool!(
        "format_range",
        "Apply only the supplied font, alignment or number-format properties.",
        Some("home.formatCells"),
        ["sheet", "range", "style"],
        []
    ),
    tool!("set_fill", "Set the range's fill to a #RRGGBB color or none.", Some("home.fillColor"), ["sheet", "range", "color"], []),
    tool!("set_ink", "Set the range's font color to #RRGGBB or auto.", Some("home.fontColor"), ["sheet", "range", "color"], []),
    tool!(
        "clear_contents",
        "Clear cell values and formulas within this rectangle without removing formatting. Matches the workbook's Clear Contents command.",
        Some("edit.clearContents"),
        ["sheet", "range"],
        []
    ),
    tool!(
        "fill_down",
        "Copy the rectangle's first row into its following rows, adjusting relative formula references.",
        Some("edit.fillDown"),
        ["sheet", "range"],
        []
    ),
    tool!(
        "fill_right",
        "Copy the rectangle's first column into its following columns, adjusting relative formula references.",
        Some("edit.fillRight"),
        ["sheet", "range"],
        []
    ),
    tool!(
        "size_rows",
        "Set the height in points of each whole row touched by the given A1 rectangle.",
        Some("home.rowHeight"),
        ["sheet", "range", "points"],
        []
    ),
    tool!(
        "size_columns",
        "Set the width in characters of each whole column touched by the given A1 rectangle.",
        Some("home.columnWidth"),
        ["sheet", "range", "chars"],
        []
    ),
    tool!(
        "sort_rows",
        "Sort the rows of the exact rectangle, using absolute worksheet column letters in priority order. header=true preserves the first row.",
        Some("data.sort"),
        ["sheet", "range", "keys", "header"],
        ["matchCase"]
    ),
    tool!(
        "enable_filter",
        "Install a worksheet AutoFilter on an unfiltered, non-table rectangle, starting with its header row. Existing filters are never toggled off.",
        Some("data.filter"),
        ["sheet", "range"],
        []
    ),
    tool!(
        "filter_column",
        "Filter a column of the active sheet's existing AutoFilter. Supply its exact range and absolute column letter. Pass matches (including an empty string for blanks) OR clear=true.",
        Some("data.filterBy"),
        ["sheet", "range", "column"],
        ["matches", "clear"]
    ),
    tool!(
        "data_bars",
        "Add conditional-format data bars in a #RRGGBB color to the given rectangle; numerical values stay visible.",
        Some("home.conditionalFormat"),
        ["sheet", "range", "color"],
        ["gradient"]
    ),
    tool!("set_comment", "Create or edit a threaded cell comment.", Some("review.newComment"), ["sheet", "cell", "text"], []),
    tool!("set_note", "Create or edit a classic cell note.", Some("review.newNote"), ["sheet", "cell", "text"], []),
    COMMENTS_TO_COLUMN,
    tool!("reply_comment", "Reply to an existing threaded cell comment.", Some("review.replyComment"), ["sheet", "cell", "text"], []),
    tool!(
        "resolve_comment",
        "Resolve or reopen an existing threaded cell comment.",
        Some("review.resolveComment"),
        ["sheet", "cell", "resolved"],
        []
    ),
    tool!(
        "create_chart",
        "Create a chart from an explicit data rectangle; type auto uses GridCraft's native recommendation. at is its optional top-left anchor.",
        Some("insert.chart"),
        ["sheet", "range", "type"],
        ["title", "at", "subtype", "width", "height"]
    ),
    tool!(
        "update_chart",
        "Change the identified chart on the active sheet; chart is its numeric ID from list_objects.",
        Some("chart.set"),
        ["sheet", "chart"],
        ["type", "title", "xTitle", "yTitle", "legend", "dataLabels", "gridlines", "at", "subtype", "width", "height"]
    ),
    tool!(
        "create_table",
        "Create a named spreadsheet table over an explicit rectangle.",
        Some("insert.table"),
        ["sheet", "range", "name", "header"],
        []
    ),
    tool!("add_sheet", "Insert and activate a worksheet with the given name.", Some("home.insertSheet"), ["name"], []),
    tool!(
        "rename_table",
        "Rename the named table on the given sheet; structured references follow the rename.",
        Some("table.rename"),
        ["sheet", "table", "name"],
        []
    ),
    tool!(
        "define_range",
        "Create a fresh workbook name for an absolute range on a visible worksheet; existing names and tables are never overwritten.",
        Some("formulas.defineName"),
        ["sheet", "range", "name"],
        []
    ),
    tool!("rename_sheet", "Rename a visible worksheet, preserving references through the engine.", Some("sheet.rename"), ["sheet", "name"], []),
    tool!(
        "save_script",
        "Store (never run) a native Automate script. Each step has a tool (set_cell, set_values, format_range, set_fill, set_ink or comments_to_column) and args including its target sheet. Set replace=true to overwrite.",
        Some("automate.newScript"),
        ["name", "steps"],
        ["replace"]
    ),
];

pub(super) fn tools() -> impl Iterator<Item = &'static Tool> {
    TOOLS.iter().chain(buttons::TOOLS).chain(layout::tools())
}
pub(super) fn lookup(name: &str) -> Result<&'static Tool, String> {
    tools().find(|t| t.name == name).ok_or_else(|| format!("Unknown Wingman tool: {name}"))
}

pub(super) fn string(max: usize) -> Json {
    json!({"type":"string","maxLength":max})
}

pub(super) fn object(properties: Json, required: &[&str]) -> Json {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

pub(super) fn field(k: &str) -> Json {
    let boolean = || json!({"type":"boolean"});
    match k {
        "tab" => json!({"type":"string","enum":ribbon::SECTIONS}),
        "section" | "group" => string(120),
        "actions" => {
            json!({"type":"array","minItems":1,"maxItems":16,"items":object(json!({"tool":string(64),"args":{"type":"object"}}), &["tool","args"])})
        }
        "operation" => json!({"type":"string","enum":["copy","move","transpose"]}),
        "layout" => json!({"type":"string","enum":["rows","columns","row"]}),
        "source" | "target" => string(42),
        "delimiter" => string(8),
        "overwrite" | "keepReferences" => boolean(),
        "fillMode" => {
            json!({"type":"string","enum":["copy","series","formats","values","extend","days","weekdays","months","years","linearTrend","growthTrend"]})
        }
        "format" => {
            json!({"type":"string","enum":["General","Number","Currency","Accounting","Short Date","Long Date","Time","Percentage","Fraction","Scientific","Text","Comma"]})
        }
        "code" => string(255),
        "width" | "height" => json!({"type":"number","minimum":32,"maximum":4096}),
        "subtype" => json!({"type":"string","enum":["clustered","stacked","stacked100","markers","stacked100Markers","lines"]}),
        "pattern" => string(PATTERN_CHARS),
        "scope" => json!({"type":"string","enum":["sheet","workbook"]}),
        "searchIn" => json!({"type":"string","enum":["all","value","display","formula","comment","error"]}),
        "regex" | "caseSensitive" => boolean(),
        "limit" => json!({"type":"integer","minimum":1,"maximum":50}),
        "cursor" => string(128),
        "direction" => json!({"type":"string","enum":["precedents","dependents"]}),
        "formula" => string(gridcraft_engine::formula::MAX_FORMULA_LEN + 1),
        "sourceColumn" | "destinationColumn" => json!({"type":"string","maxLength":3,"description":"Excel column letters, A through XFD"}),
        "mode" => json!({"type":"string","enum":["copy","move"],"default":"copy"}),
        "startRow" | "endRow" | "destinationStartRow" | "headerRow" => {
            json!({"type":"integer","minimum":1,"maximum":gridcraft_engine::core::MAX_ROWS})
        }
        "headerText" => string(32767),
        "cell" | "at" => {
            json!({"type":"string","description":"Unqualified A1 cell address. @selection requires one selected cell on the target sheet.","maxLength":20})
        }
        "range" => {
            json!({"type":"string","description":"One unqualified A1 address, rectangular A1:B5 range, or @selection on the target sheet. Whole axes only where the tool supports them.","maxLength":42})
        }
        "type" => json!({"type":"string","enum":CHARTS}),
        "kind" => json!({"type":"string","enum":["charts","comments","tables","names"]}),
        "legend" => json!({"type":"string","enum":["none","top","right","left","bottom"]}),
        "chart" | "offset" | "argumentOffset" => json!({"type":"integer","minimum":0,"maximum":u32::MAX}),
        "revision" => json!({"type":"string","minLength":64,"maxLength":64}),
        "header" | "gridlines" | "dataLabels" | "resolved" | "parse" | "replace" | "matchCase" | "clear" | "gradient" => boolean(),
        "column" => json!({"type":"string","maxLength":3,"description":"Absolute worksheet column letters, e.g. B or AA"}),
        "points" => json!({"type":"number","minimum":0.1,"maximum":409.5}),
        "chars" => json!({"type":"number","minimum":0.1,"maximum":255}),
        "keys" => {
            json!({"type":"array","minItems":1,"maxItems":8,"items":object(json!({"column":field("column"),"order":{"type":"string","enum":["asc","desc"]}}), &["column","order"])})
        }
        "matches" => json!({"type":"array","minItems":1,"maxItems":128,"items":string(255)}),
        "style" | "preset" | "lineStyle" => appearance::field(k),
        "values" => {
            json!({"type":"array","minItems":1,"maxItems":MAX_CELLS,"items":{"type":"array","minItems":1,"maxItems":MAX_CELLS,"items":{"type":["string","number","boolean","null"]}}})
        }
        "steps" => {
            json!({"type":"array","minItems":1,"maxItems":64,"items":object(json!({"tool":string(64),"args":{"type":"object"}}), &["tool","args"])})
        }
        "input" | "text" => string(32767),
        "title" | "chartTitle" | "xTitle" | "yTitle" => string(1024),
        _ => buttons::field(k).or_else(|| layout::field(k)).unwrap_or_else(|| string(255)),
    }
}

impl Tool {
    pub(super) fn params(&self) -> Json {
        let props = self
            .required
            .iter()
            .chain(self.optional)
            .map(|&k| {
                let schema = if (self.name, k) == ("create_chart", "type") {
                    json!({"type":"string","enum":std::iter::once("auto").chain(CHARTS.iter().copied()).collect::<Vec<_>>()})
                } else if (self.name, k) == ("inspect_formula", "cell") {
                    json!({"type":"string","description":"A1 cell address, optionally sheet-qualified, e.g. 'Quarter 1'!B2","maxLength":320})
                } else if matches!(self.name, "grep" | "formula_diagnostics") && k == "range" {
                    json!({"type":"string","description":"Optional A1 range on each searched sheet, e.g. A1:D100 or AB:AB","maxLength":42})
                } else {
                    field(k)
                };
                (k.into(), schema)
            })
            .collect();
        object(Json::Object(props), self.required)
    }
}
