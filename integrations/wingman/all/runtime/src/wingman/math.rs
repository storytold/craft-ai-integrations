//! GridCraft equations. LaTeX source is laid out by RaTeX (`ratex-parser`, `ratex-layout`; MIT)
//! into a [`MathList`]: plain glyph, rule and path data that the UI and the PDF writer paint
//! without calling RaTeX again.
//!
//! RaTeX is young (0.1.x), so it only ever runs inside this crate's entry points ([`layout`],
//!  [`check`]). Each one caps its input (4 KB, nesting 32, no macro definitions, at most [`MAX_CELLS`] matrix cells) and runs under
//! `catch_unwind` on unwind-enabled targets, so a stray panic becomes a [`MathError`].
//! Abort-on-panic targets still enforce the same admission limits before calling RaTeX.
//!
//! Units are em: one em is the equation's font size. Coordinates run right and down from the
//! top-left of the list's box; the baseline is at `y = height`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod admission;
use admission::check_caps;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use ratex_font::FontId;
use ratex_types::color::Color;
use ratex_types::display_item::{DisplayItem, DisplayList};
use ratex_types::path_command::PathCommand;

/// Longest source accepted, in bytes.
pub const MAX_SOURCE_BYTES: usize = 4096;
/// Deepest nesting of `{…}`, `\left…\right` and `\begin…\end` accepted.
pub const MAX_DEPTH: usize = 32;
/// Largest coordinate or size accepted in a layout, in em. `\rule{1e308em}{1em}` lays out; this
/// stops it from reaching a painter.
pub const MAX_EM: f32 = 10_000.0;
/// Most items one equation may produce.
pub const MAX_ITEMS: usize = 50_000;
/// Most matrix cells one equation may have, counting the empty cells that pad a short row to the
/// width of the widest one. A ragged matrix costs rows times the widest row, not what is typed.
pub const MAX_CELLS: usize = 2_500;

/// The error for a source over [`MAX_SOURCE_BYTES`]. It is one shared value so that a cache can
/// answer for such a source by its length alone, without reading it.
pub static SOURCE_TOO_LONG: std::sync::LazyLock<MathError> =
    std::sync::LazyLock::new(|| MathError::new(format!("An equation can be at most {MAX_SOURCE_BYTES} bytes long."), None));

/// Why an equation could not be laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MathError {
    /// The offending source, as a byte range on char boundaries, when known.
    pub span: Option<Range<usize>>,
    pub message: String,
}

impl MathError {
    fn new(message: impl Into<String>, span: Option<Range<usize>>) -> MathError {
        MathError { span, message: message.into() }
    }
}

impl std::fmt::Display for MathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MathError {}

/// A laid-out equation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MathList {
    pub items: Vec<Item>,
    /// Advance width, in em.
    pub width: f32,
    /// Height above the baseline, in em.
    pub height: f32,
    /// Depth below the baseline, in em.
    pub depth: f32,
}

impl MathList {
    /// Total height (height plus depth), in em.
    pub fn total_height(&self) -> f32 {
        self.height + self.depth
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Glyph(Glyph),
    Rule(Rule),
    Path(Path),
}

/// The typeface a glyph asks for. Painters map it onto the fonts they have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    #[default]
    Roman,
    Italic,
    Bold,
    BoldItalic,
    Sans,
    SansBold,
    SansItalic,
    Mono,
    /// A large operator or delimiter (TeX's Size1 to Size4 fonts): drawn stretched to the glyph's
    /// box rather than at the run's font size.
    Large(u8),
}

/// One character.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    /// Left edge of the glyph's box.
    pub x: f32,
    /// The glyph's baseline.
    pub y: f32,
    /// Font size, in em of the equation (1 for the main line, smaller in scripts).
    pub size: f32,
    /// The character to draw.
    pub ch: char,
    /// A plainer character to draw when no font has `ch` (`R` for `ℝ`), before giving up.
    pub alt: Option<char>,
    pub face: Face,
    /// The glyph's box (TeX metrics), already scaled by `size`: advance, height above and depth
    /// below the baseline. A painter without the glyph draws a `[?]` box this size.
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    /// An explicit colour (`\color`); `None` is the equation's own ("Automatic") colour.
    pub color: Option<[u8; 3]>,
}

/// A filled rectangle (fraction bars, radical vinculums, table rules, box borders).
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub fill: bool,
    pub x: f32,
    /// Top edge.
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Option<[u8; 3]>,
}

/// A vector outline (stretchy braces, arrows, radicals), relative to `(x, y)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub x: f32,
    pub y: f32,
    pub commands: Vec<PathCmd>,
    pub fill: bool,
    pub color: Option<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Lays `latex` out. Errors carry the offending span when RaTeX reports one.
pub fn layout(latex: &str) -> Result<MathList, MathError> {
    check_caps(latex)?;
    guarded(|| {
        let nodes = parse(latex)?;
        let options = ratex_layout::LayoutOptions::default().with_color(Color::new(0.0, 0.0, 0.0, -1.0));
        let lb = ratex_layout::layout(&nodes, &options);
        convert(&ratex_layout::to_display_list(&lb))
    })
}

/// Whether `latex` parses, without laying it out (cheap enough to run on every keystroke).
#[allow(dead_code)]
pub fn check(latex: &str) -> Result<(), MathError> {
    check_caps(latex)?;
    guarded(|| parse(latex).map(|_| ()))
}

/// Runs `f` so that a panic inside it becomes an error.
fn guarded<T>(f: impl FnOnce() -> Result<T, MathError>) -> Result<T, MathError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(MathError::new("This equation could not be laid out.", None)))
}

#[cfg(all(test, panic = "unwind"))]
thread_local! {
    /// Test hook: makes the next guarded parse panic, to prove the guard holds.
    static INJECT_PANIC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn parse(latex: &str) -> Result<Vec<ratex_parser::ParseNode>, MathError> {
    #[cfg(all(test, panic = "unwind"))]
    if INJECT_PANIC.with(|p| p.replace(false)) {
        std::panic::resume_unwind(Box::new("injected layout failure"));
    }
    ratex_parser::parse(latex).map_err(|e| {
        let span = e.loc.and_then(|l| {
            let (s, t) = (l.start.min(latex.len()), l.end.min(latex.len()));
            (latex.is_char_boundary(s) && latex.is_char_boundary(t)).then_some(s..t.max(s))
        });
        MathError::new(e.message, span)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(panic = "unwind")]
    fn parser_panics_are_contained_at_each_entry_point() {
        INJECT_PANIC.with(|p| p.set(true));
        assert!(layout("x").is_err());
        INJECT_PANIC.with(|p| p.set(true));
        assert!(check("x").is_err());
        assert!(layout("x").is_ok());
    }
    #[test]
    fn explicit_black_is_not_inherited_automatic_ink() {
        assert!(layout("x").unwrap().items.iter().any(|i| matches!(i,Item::Glyph(g) if g.color.is_none())));
        assert!(layout(r"\color{black}{x}").unwrap().items.iter().any(|i| matches!(i,Item::Glyph(g) if g.color==Some([0;3]))));
    }
}

fn color(c: &Color) -> Option<[u8; 3]> {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let rgb = [q(c.r), q(c.g), q(c.b)];
    (c.a != -1.0).then_some(rgb)
}

/// A finite value within the caps, as `f32`.
fn em(v: f64) -> Result<f32, MathError> {
    if v.is_finite() && v.abs() <= f64::from(MAX_EM) { Ok(v as f32) } else { Err(MathError::new("This equation is too large to draw.", None)) }
}

fn convert(dl: &DisplayList) -> Result<MathList, MathError> {
    if dl.items.len() > MAX_ITEMS {
        return Err(MathError::new("This equation is too large to draw.", None));
    }
    let mut items = Vec::with_capacity(dl.items.len());
    for it in &dl.items {
        items.push(match it {
            DisplayItem::GlyphPath { x, y, scale, font, char_code, color: c } => {
                Item::Glyph(glyph(em(*x)?, em(*y)?, em(*scale)?, font, *char_code, color(c))?)
            }
            DisplayItem::Line { x, y, width, thickness, color: c, .. } => {
                let t = em(*thickness)?;
                Item::Rule(Rule { fill: false, x: em(*x)?, y: em(*y)? - t / 2.0, width: em(*width)?, height: t, color: color(c) })
            }
            DisplayItem::Rect { x, y, width, height, color: c } => {
                Item::Rule(Rule { fill: true, x: em(*x)?, y: em(*y)?, width: em(*width)?, height: em(*height)?, color: color(c) })
            }
            DisplayItem::Path { x, y, commands, fill, color: c } => {
                let mut cmds = Vec::with_capacity(commands.len());
                for pc in commands {
                    cmds.push(match *pc {
                        PathCommand::MoveTo { x, y } => PathCmd::MoveTo(em(x)?, em(y)?),
                        PathCommand::LineTo { x, y } => PathCmd::LineTo(em(x)?, em(y)?),
                        PathCommand::QuadTo { x1, y1, x, y } => PathCmd::QuadTo(em(x1)?, em(y1)?, em(x)?, em(y)?),
                        PathCommand::CubicTo { x1, y1, x2, y2, x, y } => PathCmd::CubicTo(em(x1)?, em(y1)?, em(x2)?, em(y2)?, em(x)?, em(y)?),
                        PathCommand::Close => PathCmd::Close,
                    });
                }
                Item::Path(Path { x: em(*x)?, y: em(*y)?, commands: cmds, fill: *fill, color: color(c) })
            }
        });
    }
    Ok(MathList { items, width: em(dl.width)?.max(0.0), height: em(dl.height)?, depth: em(dl.depth)? })
}

fn glyph(x: f32, y: f32, size: f32, font: &str, code: u32, color: Option<[u8; 3]>) -> Result<Glyph, MathError> {
    let fid = FontId::parse(font).unwrap_or(FontId::MainRegular);
    let face = match fid {
        FontId::MainBold | FontId::FrakturBold => Face::Bold,
        FontId::MainItalic | FontId::MathItalic => Face::Italic,
        FontId::MainBoldItalic | FontId::MathBoldItalic => Face::BoldItalic,
        FontId::SansSerifRegular => Face::Sans,
        FontId::SansSerifBold => Face::SansBold,
        FontId::SansSerifItalic => Face::SansItalic,
        FontId::TypewriterRegular => Face::Mono,
        FontId::Size1Regular => Face::Large(1),
        FontId::Size2Regular => Face::Large(2),
        FontId::Size3Regular => Face::Large(3),
        FontId::Size4Regular => Face::Large(4),
        _ => Face::Roman,
    };
    let raw = char::from_u32(code).unwrap_or('\u{FFFD}');
    // Blackboard, script and Fraktur letters sit at ASCII slots in TeX's fonts; draw the Unicode
    // letter, with the ASCII one as the fallback.
    let (ch, alt) = match (fid, raw) {
        (FontId::AmsRegular, c @ ('A'..='Z' | 'k')) => (styled(c, Style::DoubleStruck), Some(c)),
        (FontId::CaligraphicRegular | FontId::ScriptRegular, c @ ('A'..='Z' | 'a'..='z')) => (styled(c, Style::Script), Some(c)),
        (FontId::FrakturRegular, c @ ('A'..='Z' | 'a'..='z')) => (styled(c, Style::Fraktur), Some(c)),
        (FontId::FrakturBold, c @ ('A'..='Z' | 'a'..='z')) => (styled(c, Style::BoldFraktur), Some(c)),
        (_, c) if (0x1D400..=0x1D7FF).contains(&code) => (c, Some(ratex_font::katex_ttf_glyph_char(fid, code))),
        (_, c) => (c, None),
    };
    let m = ratex_font::font_and_metric_for_mathematical_alphanumeric(code)
        .and_then(|(f, mc)| ratex_font::get_char_metrics(f, mc))
        .or_else(|| ratex_font::get_char_metrics(fid, code))
        .or_else(|| ratex_font::get_char_metrics_with_fallback(fid, code));
    let (w, h, d) = m.map_or((0.5, 0.7, 0.0), |m| (m.width + m.italic, m.height, m.depth));
    Ok(Glyph { x, y, size, ch, alt, face, width: em(w)? * size, height: em(h)? * size, depth: em(d)? * size, color })
}

#[derive(Clone, Copy)]
enum Style {
    DoubleStruck,
    Script,
    Fraktur,
    BoldFraktur,
}

/// The Mathematical Alphanumeric Symbols letter for `c` (Unicode 15, chapter 22.2), using the
/// Letterlike Symbols block where Unicode put a letter before the alphanumeric block existed.
fn styled(c: char, style: Style) -> char {
    let letterlike = match (style, c) {
        (Style::DoubleStruck, 'C') => Some('\u{2102}'),
        (Style::DoubleStruck, 'H') => Some('\u{210D}'),
        (Style::DoubleStruck, 'N') => Some('\u{2115}'),
        (Style::DoubleStruck, 'P') => Some('\u{2119}'),
        (Style::DoubleStruck, 'Q') => Some('\u{211A}'),
        (Style::DoubleStruck, 'R') => Some('\u{211D}'),
        (Style::DoubleStruck, 'Z') => Some('\u{2124}'),
        (Style::Script, 'B') => Some('\u{212C}'),
        (Style::Script, 'E') => Some('\u{2130}'),
        (Style::Script, 'F') => Some('\u{2131}'),
        (Style::Script, 'H') => Some('\u{210B}'),
        (Style::Script, 'I') => Some('\u{2110}'),
        (Style::Script, 'L') => Some('\u{2112}'),
        (Style::Script, 'M') => Some('\u{2133}'),
        (Style::Script, 'R') => Some('\u{211B}'),
        (Style::Script, 'e') => Some('\u{212F}'),
        (Style::Script, 'g') => Some('\u{210A}'),
        (Style::Script, 'o') => Some('\u{2134}'),
        (Style::Fraktur, 'C') => Some('\u{212D}'),
        (Style::Fraktur, 'H') => Some('\u{210C}'),
        (Style::Fraktur, 'I') => Some('\u{2111}'),
        (Style::Fraktur, 'R') => Some('\u{211C}'),
        (Style::Fraktur, 'Z') => Some('\u{2128}'),
        _ => None,
    };
    if let Some(l) = letterlike {
        return l;
    }
    let (upper, lower) = match style {
        Style::DoubleStruck => (0x1D538, 0x1D552),
        Style::Script => (0x1D49C, 0x1D4B6),
        Style::Fraktur => (0x1D504, 0x1D51E),
        Style::BoldFraktur => (0x1D56C, 0x1D586),
    };
    let code = match c {
        'A'..='Z' => upper + (c as u32 - 'A' as u32),
        'a'..='z' => lower + (c as u32 - 'a' as u32),
        _ => return c,
    };
    char::from_u32(code).unwrap_or(c)
}
