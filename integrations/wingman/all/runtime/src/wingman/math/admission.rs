//! Admission before parsing or layout.
use super::{MAX_CELLS, MAX_DEPTH, MAX_SOURCE_BYTES, MathError, SOURCE_TOO_LONG};
use std::ops::Range;

/// Control words that define or rebind macros. User macros have no use in an equation, and
/// RaTeX caps only how many expansions run, not how large they grow, so a self-referencing
/// definition whose argument doubles on every call keeps the expander busy without bound. They are
/// refused before RaTeX sees the source.
const MACRO_DEFINERS: &[&str] =
    &["def", "gdef", "edef", "xdef", "let", "futurelet", "global", "long", "newcommand", "renewcommand", "providecommand"];

/// One open `\begin…\end` environment, counted from the source text.
struct Grid {
    /// Rows ended so far (by `\\`, `\cr` or `\newline`).
    rows: usize,
    /// Cells in the current row.
    cells: usize,
    /// Cells in the widest row so far.
    widest: usize,
    populated: bool,
    cd: bool,
}

impl Grid {
    fn new(cd: bool) -> Grid {
        Grid { rows: 0, cells: 1, widest: 0, populated: false, cd }
    }
    fn end_row(&mut self) {
        self.widest = self.widest.max(self.cells);
        self.rows += 1;
        self.cells = 1;
        self.populated = false;
    }
    /// The padded grid RaTeX lays out and `to_omml` writes: every row as wide as the widest.
    fn padded_cells(&self) -> usize {
        (self.rows + usize::from(self.populated || self.rows == 0)).saturating_mul(self.widest.max(self.cells))
    }
}

/// The size, nesting, macro and matrix caps, checked before RaTeX sees the source.
pub(super) fn check_caps(latex: &str) -> Result<(), MathError> {
    if latex.len() > MAX_SOURCE_BYTES {
        return Err(SOURCE_TOO_LONG.clone());
    }
    // `%` starts a comment, except inside the address of `\href` and `\url`, where RaTeX reads it
    // as a character. Which one it is decides what the rest of the line means, so the two are not
    // allowed together.
    if latex.contains('%') && (latex.contains("\\href") || latex.contains("\\url")) {
        return Err(MathError::new("A % can't be combined with a link in an equation.", latex.find('%').map(|i| i..i + 1)));
    }
    let mut depth = 0usize;
    let mut grids: Vec<Grid> = Vec::new();
    let mut cells_total = 0usize;
    let mut chars = latex.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !c.is_whitespace()
            && !matches!(c, '\\' | '%')
            && let Some(g) = grids.last_mut()
        {
            g.populated = true;
        }
        let open = match c {
            '\\' => {
                // A control word (letters and `@`, as RaTeX's lexer reads it), or an escaped
                // character (`\{` is not a group).
                let mut word = String::new();
                while let Some(&(_, n)) = chars.peek() {
                    if n.is_ascii_alphabetic() || n == '@' {
                        word.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if word.is_empty() {
                    if let Some((_, n)) = chars.next()
                        && let Some(g) = grids.last_mut()
                    {
                        if n == '\\' {
                            g.end_row();
                        } else {
                            g.populated = true;
                        }
                    }
                    continue;
                }
                if MACRO_DEFINERS.contains(&word.as_str()) {
                    return Err(MathError::new("Macro definitions are not supported in equations.", Some(i..i + 1 + word.len())));
                }
                if !matches!(word.as_str(), "cr" | "newline" | "end")
                    && let Some(g) = grids.last_mut()
                {
                    g.populated = true;
                }
                match word.as_str() {
                    "verb" => {
                        // Verbatim text runs to the next copy of its delimiter, whatever it
                        // holds: no group, comment, row or definition starts inside it.
                        if chars.peek().is_some_and(|&(_, n)| n == '*') {
                            chars.next();
                        }
                        if let Some((_, delim)) = chars.next() {
                            for (_, n) in chars.by_ref() {
                                if n == delim {
                                    break;
                                }
                            }
                        }
                        None
                    }
                    // RaTeX reads `\newline` as `\\`, so it ends a row like `\cr` does.
                    "cr" | "newline" => {
                        if let Some(g) = grids.last_mut() {
                            g.end_row();
                        }
                        None
                    }
                    "begin" => {
                        if let Some(n) = alignat_columns(latex.get(i + 6..).unwrap_or_default())
                            && n > MAX_ALIGNAT_PAIRS
                        {
                            return Err(MathError::new(
                                format!("An alignment can declare at most {MAX_ALIGNAT_PAIRS} column pairs."),
                                Some(i..i + 6),
                            ));
                        }
                        grids.push(Grid::new(environment_prefix(latex.get(i + 6..).unwrap_or_default()).starts_with("{CD}")));
                        Some(true)
                    }
                    "end" => {
                        if let Some(g) = grids.pop() {
                            cells_total = cells_total.saturating_add(g.padded_cells());
                            if cells_total > MAX_CELLS {
                                return Err(too_many_cells(i..i + 1 + word.len()));
                            }
                        }
                        Some(false)
                    }
                    "left" => Some(true),
                    "right" => Some(false),
                    _ => None,
                }
            }
            '&' | '@' => {
                // `@` makes an arrow cell and an empty cell beside it in a `CD` diagram.
                if let Some(g) = grids.last_mut() {
                    g.cells += if c == '@' { usize::from(g.cd) * 2 } else { 1 };
                }
                None
            }
            '%' => {
                // A comment runs to the end of the line.
                for (_, n) in chars.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
                None
            }
            '{' => Some(true),
            '}' => Some(false),
            _ => None,
        };
        match open {
            Some(true) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(MathError::new(format!("Equations can nest at most {MAX_DEPTH} levels deep."), Some(i..i + c.len_utf8())));
                }
            }
            Some(false) => depth = depth.saturating_sub(1),
            None => {}
        }
    }
    // An environment left open is a syntax error for the parser to report, but it still counts.
    for g in grids {
        cells_total = cells_total.saturating_add(g.padded_cells());
    }
    if cells_total > MAX_CELLS {
        return Err(too_many_cells(latex.len()..latex.len()));
    }
    Ok(())
}

/// Most column pairs `\begin{alignedat}{N}` may ask for. RaTeX allocates 2N column specs before
/// it lays anything out.
const MAX_ALIGNAT_PAIRS: usize = 50;

/// N of `{alignat}{N}`, `{alignat*}{N}` or `{alignedat}{N}` at the start of `rest` (just after
/// `\begin`). `usize::MAX` when the count is present but is not a plain digit string RaTeX reads
/// the same way (too long, or hidden by a comment, inner spaces or a macro): refused, not skipped.
/// An environment name that is computed (contains `\` or `{`) is refused the same way.
///
/// RaTeX reads the environment name and the count through its lexer, which drops comments and
/// spaces, so they are dropped here too before the two groups are compared.
fn alignat_columns(rest: &str) -> Option<usize> {
    let kept = environment_prefix(rest);
    let group = kept.strip_prefix('{')?;
    let Some((name, after)) = group.split_once('}') else {
        return Some(usize::MAX);
    };
    if name.contains(['\\', '{']) {
        return Some(usize::MAX);
    }
    if !matches!(name, "alignat" | "alignat*" | "alignedat") {
        return None;
    }
    let Some(digits) = after.strip_prefix('{').and_then(|a| a.split_once('}')).map(|(d, _)| d) else {
        return Some(usize::MAX);
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Some(usize::MAX);
    }
    Some(digits.parse().unwrap_or(usize::MAX))
}

fn environment_prefix(rest: &str) -> String {
    // Enough for the longest name and any count that fits `usize`; a longer count is refused.
    const WINDOW: usize = 64;
    let mut kept = String::new();
    let mut chars = rest.chars();
    while kept.len() < WINDOW {
        match chars.next() {
            None => break,
            Some('%') => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
            }
            Some(c) if c.is_whitespace() => {}
            Some(c) => kept.push(c),
        }
    }
    kept
}

fn too_many_cells(span: Range<usize>) -> MathError {
    MathError::new(format!("An equation can have at most {MAX_CELLS} matrix cells (rows times the widest row)."), Some(span))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_empty_rows_and_literal_at_signs_do_not_inflate_matrices() {
        let first = std::iter::repeat_n("x", 50).collect::<Vec<_>>().join("&");
        let rows = std::iter::once(first).chain(std::iter::repeat_n("x".to_owned(), 49)).collect::<Vec<_>>().join("\\\\");
        assert!(check_caps(&format!("\\begin{{matrix}}{rows}\\\\ \\end{{matrix}}")).is_ok());
        assert!(check_caps(&format!("\\begin{{matrix}}{rows}\\\\x\\end{{matrix}}")).is_err());
        let row = std::iter::repeat_n("@", 30).collect::<Vec<_>>().join("&");
        let rows = std::iter::repeat_n(row, 30).collect::<Vec<_>>().join("\\\\");
        assert!(check_caps(&format!("\\begin{{matrix}}{rows}\\end{{matrix}}")).is_ok());
        assert!(check_caps(&format!("\\begin{{CD}}{rows}\\end{{CD}}")).is_err());
    }
}
