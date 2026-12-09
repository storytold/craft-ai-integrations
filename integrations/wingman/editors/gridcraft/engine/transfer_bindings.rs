//! A cross-sheet cut qualifies native A1 references. Names, named LAMBDA calls, relative
//! names and structured references have other lookup rules; don't silently change them.
use super::{Request, Result, TRANSFER, Workbook, bad};
use gridcraft_formula::{Expr, SheetSel, StructItem};
use std::collections::BTreeSet;

struct Names<'a> {
    wb: &'a Workbook,
    checked: BTreeSet<(Option<usize>, usize, usize, String)>,
    shifted: bool,
}
impl Names<'_> {
    fn expression(&mut self, e: &Expr, from: usize, to: usize, definition: bool, depth: usize) -> Result<()> {
        if depth > 64 {
            return Err(bad(TRANSFER, "A defined name is nested too deeply to verify its binding."));
        }
        struct Scope<'a> {
            name: &'a str,
            outer: Option<std::rc::Rc<Scope<'a>>>,
        }
        let mut pending = vec![(e, None::<std::rc::Rc<Scope<'_>>>)];
        while let Some((e, scope)) = pending.pop() {
            let bound = |name: &str| {
                let mut at = scope.as_deref();
                while let Some(binding) = at {
                    if gridcraft_formula::same_name(binding.name, name) {
                        return true;
                    }
                    at = binding.outer.as_deref();
                }
                false
            };
            match e {
                Expr::Call(name, args) if name == "LET" && args.len() >= 3 && args.len() % 2 == 1 => {
                    let mut scope = scope;
                    for [name, value] in args[..args.len() - 1].as_chunks::<2>().0 {
                        pending.push((value, scope.clone()));
                        if let Expr::Name(name) = name {
                            scope = Some(std::rc::Rc::new(Scope { name, outer: scope }));
                        }
                    }
                    pending.push((&args[args.len() - 1], scope));
                    continue;
                }
                Expr::Call(name, args) if name == "LAMBDA" && !args.is_empty() => {
                    let mut scope = scope;
                    for arg in &args[..args.len() - 1] {
                        if let Expr::Name(name) = arg {
                            scope = Some(std::rc::Rc::new(Scope { name, outer: scope }));
                        }
                    }
                    pending.push((&args[args.len() - 1], scope));
                    continue;
                }
                Expr::Name(n) if !bound(n) => self.name(n, from, to, depth)?,
                Expr::Call(n, _) if from != to && (n.eq_ignore_ascii_case("INDIRECT") || n.eq_ignore_ascii_case("SHEET")) => {
                    return Err(bad(TRANSFER, "This formula resolves its worksheet at evaluation time; it cannot safely move between sheets."));
                }
                Expr::Call(n, _) if !bound(n) => self.name(n, from, to, depth)?,
                Expr::Struct(s) if s.table.is_empty() || s.specifiers.contains(&StructItem::ThisRow) && self.shifted => {
                    return Err(bad(TRANSFER, "This structured reference depends on the formula's table or row."));
                }
                Expr::Ref(r)
                    if definition
                        && ((from != to && r.sheet == SheetSel::Current) || (self.shifted && gridcraft_formula::adjust::has_relative_refs(e))) =>
                {
                    return Err(bad(TRANSFER, "A defined name's reference is relative to its caller's sheet or cell."));
                }
                _ => {}
            }
            match e {
                Expr::Array(rows) => pending.extend(rows.iter().flatten().rev().map(|e| (e, scope.clone()))),
                Expr::Unary(_, e) | Expr::Paren(e) => pending.push((e, scope)),
                Expr::Binary(_, a, b) => {
                    pending.push((b, scope.clone()));
                    pending.push((a, scope));
                }
                Expr::Call(_, args) => pending.extend(args.iter().rev().map(|e| (e, scope.clone()))),
                Expr::Invoke(callee, args) => {
                    pending.extend(args.iter().rev().map(|e| (e, scope.clone())));
                    pending.push((callee, scope));
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn name(&mut self, n: &str, from: usize, to: usize, depth: usize) -> Result<()> {
        // Mirrors calc::eval::name: qualified names resolve on the named sheet, but a
        // workbook-scoped definition still evaluates in the formula's calling sheet.
        let (a, b, bare) = if let Some((sheet, name)) = n.rsplit_once('!') {
            let Some(i) = self.wb.sheet_index(sheet) else { return Ok(()) };
            (i, i, name)
        } else {
            (from, to, n)
        };
        let before = self.wb.name(bare, a);
        let after = self.wb.name(bare, b);
        match (before, after) {
            (None, None) => Ok(()), // a built-in, lexical binding, table name, or already unbound
            (Some(l), Some(r)) if std::ptr::eq(l, r) => {
                let src = l.scope.unwrap_or(from);
                let dst = l.scope.unwrap_or(to);
                if !self.checked.insert((l.scope, src, dst, l.name.to_ascii_lowercase())) {
                    return Ok(());
                }
                let expr = gridcraft_formula::parse_name(&l.formula).map_err(|_| bad(TRANSFER, "Cannot verify a defined-name formula."))?;
                self.expression(&expr, src, dst, true, depth + 1)
            }
            _ => Err(bad(TRANSFER, "A defined name resolves differently on the destination sheet. Qualify it or use a stable workbook name.")),
        }
    }
}

pub(super) fn guard(wb: &Workbook, v: &Request) -> Result<()> {
    let sh = &wb.sheets[v.from];
    let mut names = Names { wb, checked: BTreeSet::new(), shifted: v.src.start != v.at };
    for (_, cell) in sh.cells.iter_range(v.src) {
        if v.from != v.to && cell.py.is_some() {
            return Err(bad(TRANSFER, "Python cells can resolve workbook names at runtime and cannot safely move between sheets."));
        }
        if let Some(f) = &cell.formula {
            f.with_expr(|e| names.expression(e, v.from, v.to, false, 0))
                .ok_or_else(|| bad(TRANSFER, "An unsupported formula cannot move between sheets."))??;
        }
    }
    // Validation and CF rules travel with their cells and native cut qualifies only A1 nodes.
    for f in sh
        .validations
        .iter()
        .filter(|r| r.ranges.iter().any(|a| a.intersects(&v.src)))
        .flat_map(|r| r.formulas())
        .chain(sh.cond_formats.iter().filter(|r| r.ranges.iter().any(|a| a.intersects(&v.src))).flat_map(|r| r.rule.formulas()))
    {
        if !f.is_empty() {
            let e = gridcraft_formula::parse(f.trim_start_matches('=')).map_err(|_| bad(TRANSFER, "Cannot verify a transferred rule formula."))?;
            names.expression(&e, v.from, v.to, false, 0)?;
        }
    }
    Ok(())
}

pub(super) fn guard_callers(wb: &Workbook, v: &Request) -> Result<()> {
    // A single rewritten definition cannot preserve the meanings at multiple callers of a
    // relative name. This applies even when none of those callers is in the moved block.
    // Global unqualified absolute references also lack one unambiguous host sheet.
    for n in &wb.names {
        let Ok(e) = gridcraft_formula::parse_name(&n.formula) else { continue };
        let mut ambiguous = false;
        e.walk(&mut |e| {
            if let Expr::Ref(r) = e {
                let on_source = match &r.sheet {
                    SheetSel::Current => n.scope.is_none_or(|i| i == v.from),
                    SheetSel::Named(sheet) => wb.sheet_index(sheet) == Some(v.from),
                    SheetSel::Span(first, last) => {
                        wb.sheet_index(first).zip(wb.sheet_index(last)).is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&v.from))
                    }
                };
                ambiguous |= on_source
                    && (gridcraft_formula::adjust::has_relative_refs(e) && possible_range(&r.kind).intersects(&v.src)
                        || (n.scope.is_none() && r.sheet == SheetSel::Current && r.range().intersects(&v.src)));
            }
        });
        if ambiguous {
            return Err(bad(TRANSFER, "A defined name has a caller-relative reference that may read the moved cells."));
        }
    }
    Ok(())
}

fn possible_range(kind: &gridcraft_formula::RefKind) -> gridcraft_core::RangeRef {
    use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
    use gridcraft_formula::RefKind;
    let axis = |a: u32, fixed_a: bool, b: u32, fixed_b: bool, max: u32| if fixed_a && fixed_b { (a.min(b), a.max(b)) } else { (0, max - 1) };
    let (rows, cols) = match kind {
        RefKind::Cell(a) => (axis(a.row, a.row_abs, a.row, a.row_abs, MAX_ROWS), axis(a.col, a.col_abs, a.col, a.col_abs, MAX_COLS)),
        RefKind::Range(a, b) => (axis(a.row, a.row_abs, b.row, b.row_abs, MAX_ROWS), axis(a.col, a.col_abs, b.col, b.col_abs, MAX_COLS)),
        RefKind::Rows(a, af, b, bf) => (axis(*a, *af, *b, *bf, MAX_ROWS), (0, MAX_COLS - 1)),
        RefKind::Cols(a, af, b, bf) => ((0, MAX_ROWS - 1), axis(*a, *af, *b, *bf, MAX_COLS)),
    };
    RangeRef::new(CellRef::new(rows.0, cols.0), CellRef::new(rows.1, cols.1))
}

#[test]
fn caller_relative_names_still_respect_their_fixed_axis() {
    let Expr::Ref(reference) = gridcraft_formula::parse_name("$B1").unwrap() else { panic!("reference") };
    let possible = possible_range(&reference.kind);
    assert!(!possible.intersects(&gridcraft_core::RangeRef::parse("A1").unwrap()));
    assert!(possible.intersects(&gridcraft_core::RangeRef::parse("B10000").unwrap()));
}
