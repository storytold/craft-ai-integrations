//! Explicit clipboard-neutral block edits. Neither the mouse selection nor the OS clipboard is input.
use super::{Clipboard, EngineError, Json, RangeRef, Result, Session, bad, edit, json, paste_special::paste_snapshot};
use gridcraft_core::{CellRef, Value};
use gridcraft_model::{Sheet, Visibility, Workbook};

#[path = "transfer_bindings.rs"]
mod bindings;

const TRANSFER: &str = "range.transfer";
const RESHAPE: &str = "range.reshapeDelimited";
const MAX_BLOCK: u64 = 262_144;
const MAX_FIELDS: usize = 65_536;
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;

struct Request {
    from: usize,
    to: usize,
    src: RangeRef,
    at: CellRef,
    overwrite: bool,
}

fn target(wb: &Workbook, name: &str, id: &str) -> Result<usize> {
    let i = wb.sheet_index(name).filter(|&i| wb.sheets[i].visibility == Visibility::Visible).ok_or_else(|| bad(id, "No such visible worksheet."))?;
    if wb.sheets[i].is_protected() {
        return Err(bad(id, "Unprotect the worksheet before transferring cells."));
    }
    Ok(i)
}

// Trim only the unbounded dimension. Keep interior gaps, style-only cells and standalone
// notes. A distant entry in column Z must not turn A:A into a million-row block.
fn source(sh: &Sheet, r: RangeRef, id: &str) -> Result<RangeRef> {
    if r.is_full_cols() && r.is_full_rows() {
        return Err(bad(id, "Specify a block, not the entire worksheet."));
    }
    if !r.is_full_cols() && !r.is_full_rows() {
        return Ok(r);
    }
    let mut extent = None::<RangeRef>;
    let mut include = |area: RangeRef| {
        if let Some(part) = r.intersection(&area) {
            let used = extent.map_or(part, |prev| prev.union(&part));
            let cells =
                if r.is_full_cols() { u64::from(used.height()) * u64::from(r.width()) } else { u64::from(r.height()) * u64::from(used.width()) };
            if cells > MAX_BLOCK {
                return Err(bad(id, format!("Limit the occupied source to {MAX_BLOCK} positions.")));
            }
            extent = Some(used);
        }
        Ok(())
    };
    if r.is_full_cols() {
        // Row-major sparse storage directly yields the first/last occupied rows.
        let mut cells = sh.cells.iter_range(r);
        if let Some((at, _)) = cells.next() {
            include(RangeRef::cell(at))?;
        }
        if let Some((at, _)) = cells.next_back() {
            include(RangeRef::cell(at))?;
        }
    } else {
        for (at, _) in sh.cells.iter_range(r) {
            include(RangeRef::cell(at))?;
        }
    }
    for at in sh.comments.keys().chain(sh.hyperlinks.keys()).chain(sh.cell_pictures.keys()).chain(sh.spill.keys()) {
        if r.contains(*at) {
            include(RangeRef::cell(*at))?;
        }
    }
    for &area in sh.merges.iter().chain(sh.validations.iter().flat_map(|v| &v.ranges)).chain(sh.cond_formats.iter().flat_map(|v| &v.ranges)) {
        include(area)?;
    }
    let used = extent.ok_or_else(|| bad(id, "No occupied source cells in this row or column."))?;
    Ok(if r.is_full_cols() {
        RangeRef::new(CellRef::new(used.start.row, r.start.col), CellRef::new(used.end.row, r.end.col))
    } else {
        RangeRef::new(CellRef::new(r.start.row, used.start.col), CellRef::new(r.end.row, used.end.col))
    })
}

impl Request {
    fn read(s: &Session, p: &Json, id: &str) -> Result<Self> {
        let d = s.doc()?;
        if d.read_only_source.is_some() {
            return Err(bad(id, "This workbook was opened read-only."));
        }
        let from = target(&d.wb, p["sheet"].as_str().ok_or_else(|| bad(id, "Specify the source worksheet by name."))?, id)?;
        let to = match p.get("destinationSheet") {
            None => from,
            Some(n) => target(&d.wb, n.as_str().ok_or_else(|| bad(id, "Expected a destination worksheet name."))?, id)?,
        };
        let range = p["source"].as_str().and_then(RangeRef::parse).ok_or_else(|| bad(id, "Expected an unqualified source range."))?;
        let src = source(&d.wb.sheets[from], range, id)?;
        if src.count() > MAX_BLOCK {
            return Err(bad(id, format!("Limit the source to {MAX_BLOCK} positions.")));
        }
        let at = p["at"].as_str().and_then(CellRef::parse).ok_or_else(|| bad(id, "Specify the top-left destination as one A1 cell."))?;
        let overwrite = match p.get("overwrite") {
            None => false,
            Some(v) => v.as_bool().ok_or_else(|| bad(id, "overwrite must be true or false."))?,
        };
        Ok(Self { from, to, src, at, overwrite })
    }
    fn dest(&self, rows: u32, cols: u32, id: &str) -> Result<RangeRef> {
        let end = self
            .at
            .offset(i64::from(rows) - 1, i64::from(cols) - 1)
            .ok_or_else(|| bad(id, "The complete result would extend beyond the worksheet."))?;
        Ok(RangeRef::new(self.at, end))
    }
}

fn shared_guard(sh: &Sheet, r: RangeRef, id: &str) -> Result<()> {
    let reason = if sh.rows.range(r.start.row..=r.end.row).any(|(_, l)| l.hidden) || sh.cols.range(r.start.col..=r.end.col).any(|(_, l)| l.hidden) {
        "contains hidden rows or columns"
    } else if sh.tables.iter().any(|t| t.range.intersects(&r))
        || sh.pivots.iter().any(|x| x.last_range.unwrap_or(RangeRef::cell(x.anchor)).intersects(&r))
        || sh.autofilter.as_ref().is_some_and(|af| af.range.intersects(&r))
    {
        "intersects a table, filter or PivotTable"
    } else if sh.spill_ranges.values().any(|a| a.intersects(&r)) {
        "intersects an array or spill"
    } else if sh.sparklines.iter().any(|x| r.contains(x.cell)) {
        "contains a sparkline"
    } else {
        return Ok(());
    };
    Err(bad(id, format!("{}!{} {reason}. Choose a regular cell block.", sh.name, r.a1())))
}

fn check_dest(sh: &Sheet, dest: RangeRef, v: &Request, id: &str, same_source_move: bool, formats: bool) -> Result<()> {
    shared_guard(sh, dest, id)?;
    let moving = |c| same_source_move && v.src.contains(c);
    if sh.merges.iter().any(|m| m.intersects(&dest) && !(same_source_move && v.src.contains_range(m))) {
        return Err(bad(id, "Unmerge the destination first."));
    }
    if v.overwrite {
        return Ok(());
    }
    let occupied = sh.cells.iter_range(dest).any(|(at, c)| !moving(at) && (formats || c.has_content()))
        || sh
            .comments
            .keys()
            .chain(sh.hyperlinks.keys())
            .chain(sh.cell_pictures.keys())
            .chain(sh.spill.keys())
            .any(|at| dest.contains(*at) && !moving(*at))
        || sh
            .validations
            .iter()
            .flat_map(|v| &v.ranges)
            .chain(sh.cond_formats.iter().flat_map(|c| &c.ranges))
            .any(|r| r.intersection(&dest).is_some_and(|part| !(same_source_move && v.src.contains_range(&part))));
    if occupied {
        return Err(EngineError::Confirm(format!(
            "{}!{} is occupied. Choose an empty destination or explicitly approve overwrite.",
            sh.name,
            dest.a1()
        )));
    }
    Ok(())
}

pub(super) fn transfer(s: &mut Session, p: &Json) -> Result<Json> {
    let v = Request::read(s, p, TRANSFER)?;
    let (cut, transpose) = match p.get("operation").map(Json::as_str) {
        None | Some(Some("copy")) => (false, false),
        Some(Some("move")) => (true, false),
        Some(Some("transpose")) => (false, true),
        _ => return Err(bad(TRANSFER, "Use copy, move, or transpose (a transposed copy).")),
    };
    let dest = if transpose { v.dest(v.src.width(), v.src.height(), TRANSFER)? } else { v.dest(v.src.height(), v.src.width(), TRANSFER)? };
    let d = s.doc()?;
    let from = &d.wb.sheets[v.from];
    let to = &d.wb.sheets[v.to];
    let hits_array = if v.from == v.to {
        from.cells.legacy_array_intersects_any(&[v.src, dest])
    } else {
        from.cells.legacy_array_intersects(v.src) || to.cells.legacy_array_intersects(dest)
    };
    if hits_array {
        return Err(bad(TRANSFER, "The transfer intersects a legacy array."));
    }
    shared_guard(from, v.src, TRANSFER)?;
    if from.merges.iter().any(|m| m.intersects(&v.src) && (transpose || !v.src.contains_range(m))) {
        return Err(bad(TRANSFER, "Unmerge first, or copy/move the entire merged block without transposing it."));
    }
    if !cut && from.cond_formats.iter().any(|c| c.ranges.iter().any(|r| v.src.intersects(r))) {
        return Err(bad(
            TRANSFER,
            "A native cell copy does not carry conditional-format rules. Move the block or choose a source without those rules.",
        ));
    }
    // Literal copies carry the stored formula text; only rewriting a reference needs a parsed tree.
    let verbatim = !cut && p.get("keepReferences").and_then(Json::as_bool) == Some(true);
    if !verbatim && from.cells.iter_range(v.src).any(|(_, c)| c.formula.as_ref().is_some_and(|f| f.with_expr(|_| ()).is_none())) {
        return Err(bad(TRANSFER, "An unsupported source formula cannot be relocated without loss."));
    }
    if cut {
        bindings::guard_callers(&d.wb, &v)?;
        bindings::guard(&d.wb, &v)?;
    }
    if v.from == v.to && dest == v.src && !transpose {
        return Err(bad(TRANSFER, "Source and destination are the same block."));
    }
    check_dest(to, dest, &v, TRANSFER, cut && v.from == v.to, true)?;
    // Reuse native relative formula copying and workbook-wide cut-reference retargeting.
    // Do not render the source as TSV, consume the user's pending cut, or move the selection.
    let receipt = json!({"sheet":from.name,"source":v.src.a1(),"destinationSheet":to.name,"destination":dest.a1()});
    let selection = d.selection.clone();
    let clip = Clipboard {
        wb: d.wb.clone(),
        sheet: v.from,
        range: v.src,
        selected: v.src,
        cut,
        doc_uid: d.uid,
        text: String::new(),
        areas: vec![],
        trust: d.trust,
    };
    let mut paste = json!({"what":"all","at":v.at.a1(),"sheet":v.to,"transpose":transpose});
    if let Some(keep) = p.get("keepReferences") {
        paste["keepReferences"] = keep.clone();
    }
    let result = paste_snapshot(s, &paste, &clip, v.overwrite.then_some(dest));
    s.doc_mut()?.selection = selection;
    result?;
    Ok(receipt)
}

pub(super) fn reshape(s: &mut Session, p: &Json) -> Result<Json> {
    use std::borrow::Cow;
    let v = Request::read(s, p, RESHAPE)?;
    let layout = match p.get("layout").map(Json::as_str) {
        None => "rows",
        Some(Some(s @ ("rows" | "columns" | "row"))) => s,
        _ => return Err(bad(RESHAPE, "Use rows, columns or row.")),
    };
    let delimiter = p["delimiter"].as_str().ok_or_else(|| bad(RESHAPE, "Specify one literal delimiter character."))?;
    let mut chars = delimiter.chars();
    let delimiter = chars
        .next()
        .filter(|c| *c != '"' && *c != '\0' && chars.next().is_none())
        .ok_or_else(|| bad(RESHAPE, "Specify a single delimiter other than double quote or NUL."))?;
    if v.src.width() != 1 && v.src.height() != 1 {
        return Err(bad(RESHAPE, "Specify one source column or row."));
    }
    if v.src.count() > MAX_FIELDS as u64 {
        return Err(bad(RESHAPE, "Too many source cells; use a smaller range."));
    }
    let d = s.doc()?;
    let from = &d.wb.sheets[v.from];
    let to = &d.wb.sheets[v.to];
    if from.rows.range(v.src.start.row..=v.src.end.row).any(|(_, l)| l.hidden)
        || from.cols.range(v.src.start.col..=v.src.end.col).any(|(_, l)| l.hidden)
        || from.merges.iter().any(|m| m.intersects(&v.src))
    {
        return Err(bad(RESHAPE, "Choose unmerged, visible source cells."));
    }
    let mut parsed = Vec::new();
    let mut bytes = 0usize;
    let mut fields = 0usize;
    let mut longest = 0usize;
    for at in v.src.iter() {
        if from.cell_pictures.contains_key(&at) {
            return Err(bad(RESHAPE, format!("{} contains an image, not delimited text.", at.a1())));
        }
        let text = match from.value_ref(at) {
            None | Some(Value::Empty) => Cow::Borrowed(""),
            Some(Value::Text(t)) => Cow::Borrowed(t.as_ref()),
            Some(v @ (Value::Number(_) | Value::Bool(_))) => Cow::Owned(v.display()),
            _ => return Err(bad(RESHAPE, format!("{} does not contain text or a scalar value.", at.a1()))),
        };
        bytes = bytes.saturating_add(text.len());
        if bytes > MAX_TEXT_BYTES || text.encode_utf16().take(32768).count() > 32767 {
            return Err(bad(RESHAPE, "Source text exceeds the per-cell or transfer size limit."));
        }
        let parts = crate::cmd::data::split_delimited(&text, &[delimiter], false, '"');
        fields += parts.len();
        if fields > MAX_FIELDS {
            return Err(bad(RESHAPE, "Too many fields. Split the source into smaller blocks."));
        }
        longest = longest.max(parts.len());
        parsed.push(parts);
    }
    // Each field is literal. Never feed strings beginning with '=' (or ambiguous dates,
    // leading zeroes, etc.) through typed cell entry. All reads precede all writes.
    let (rows, cols) = match layout {
        "row" => (1, fields),
        "columns" => (longest, parsed.len()),
        _ => (parsed.len(), longest),
    };
    let dest = v.dest(rows as u32, cols as u32, RESHAPE)?;
    if to.cells.legacy_array_intersects(dest) {
        return Err(bad(RESHAPE, "The destination intersects a legacy array."));
    }
    if dest.count() > MAX_BLOCK {
        return Err(bad(RESHAPE, "The result is too wide or tall; split the source into smaller blocks."));
    }
    if to.validations.iter().any(|dv| dv.ranges.iter().any(|r| r.intersects(&dest)))
        || to.cond_formats.iter().any(|cf| cf.ranges.iter().any(|r| r.intersects(&dest)))
    {
        return Err(bad(RESHAPE, "Choose an output area without validation or conditional-format rules."));
    }
    check_dest(to, dest, &v, RESHAPE, false, false)?;
    let receipt = json!({"sheet":from.name,"source":v.src.a1(),"destinationSheet":to.name,"destination":dest.a1(),"fields":fields});
    edit(s, |cx| {
        let mut index = 0;
        for (i, row) in parsed.into_iter().enumerate() {
            // A ragged record occupies its share of the advertised rectangle, including
            // empty trailing fields. Flattened output has no padding.
            let width = if layout == "row" { row.len() } else { longest };
            for (j, text) in row.into_iter().map(Some).chain(std::iter::repeat(None)).take(width).enumerate() {
                let (dr, dc) = match layout {
                    "row" => (0, index),
                    "columns" => (j, i),
                    _ => (i, j),
                };
                let at = CellRef::new(v.at.row + dr as u32, v.at.col + dc as u32);
                let sh = cx.sheet_mut(v.to)?;
                if text.is_none()
                    && !(v.overwrite
                        && (sh.cell(at).is_some_and(|c| c.has_content())
                            || sh.comments.contains_key(&at)
                            || sh.hyperlinks.contains_key(&at)
                            || sh.cell_pictures.contains_key(&at)))
                {
                    continue;
                }
                if v.overwrite {
                    sh.comments.remove(&at);
                    sh.hyperlinks.remove(&at);
                    sh.cell_pictures.remove(&at);
                }
                sh.set_value(at, text.as_deref().filter(|t| !t.is_empty()).map_or(Value::Empty, Value::text));
                cx.touch(v.to, at);
                index += 1;
            }
        }
        Ok(())
    })?;
    Ok(receipt)
}

#[cfg(test)]
#[path = "range_transfer_tests.rs"]
mod tests;
