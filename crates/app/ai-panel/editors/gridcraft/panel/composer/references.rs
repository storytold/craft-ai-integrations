//! A mention is explicit workbook context, not an instruction hidden in pasted code or an email.

use std::ops::Range;

use super::MENTIONS;

pub(super) fn boundary(before: &str) -> bool {
    before.chars().next_back().is_none_or(|ch| ch.is_whitespace() || matches!(ch, '(' | '[' | '{' | '"' | '\'' | '“' | '‘' | '*' | '_' | '~'))
}

pub(super) fn in_code(text: &str, at: usize) -> bool {
    craft_ai_agents::wingman::markdown_code_ranges(text).iter().any(|span| span.contains(&at))
}

pub(super) fn looks_like_a1(token: &str) -> bool {
    a1_shape(token, 3)
}

fn a1_shape(token: &str, max_column_letters: usize) -> bool {
    let cell = |s: &str| {
        let s = s.strip_prefix('$').unwrap_or(s);
        let letters = s.bytes().take_while(u8::is_ascii_alphabetic).count();
        let row = s[letters..].strip_prefix('$').unwrap_or(&s[letters..]);
        (1..=max_column_letters).contains(&letters) && !row.is_empty() && row.bytes().all(|c| c.is_ascii_digit())
    };
    match token.split_once(':') {
        Some((a, b)) => cell(a) && cell(b),
        None => cell(token),
    }
}

fn token_len(s: &str) -> usize {
    s.bytes().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b':')).count()
}

const BAD_TARGET: &str = "Use an A1 cell or range, optionally on a visible sheet: @read 'Q1 Sales'!B2:D8.";

struct Target<'a> {
    sheet: Option<String>,
    address: &'a str,
    consumed: usize,
}

fn sheet_word(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '$')
}

fn has_sheet_operand(tail: &str) -> bool {
    tail.strip_prefix('!').and_then(|s| s.chars().next()).is_some_and(|c| sheet_word(c) || matches!(c, '[' | '\'' | ':'))
}

pub(super) fn starts_qualified(s: &str) -> bool {
    has_sheet_operand(s.trim_start_matches(sheet_word))
}

#[derive(Clone, Copy, PartialEq)]
enum ReadForm {
    Direct,   // @B2:D8
    Optional, // @read with an optional address
    Required, // @read: must be followed by an address
}

fn sheet_prefix(s: &str, explicit: bool) -> Result<Option<(String, usize)>, String> {
    if s.starts_with('[') {
        return Err("Workbook references cannot attach an external workbook.".into());
    }
    if s.starts_with('\'') {
        let mut chars = s.char_indices().skip(1).peekable();
        let mut name = String::new();
        while let Some((at, ch)) = chars.next() {
            if at > 512 || name.len() > 256 {
                return Err(BAD_TARGET.into());
            }
            match ch {
                '\'' if chars.next_if(|(_, c)| *c == '\'').is_some() => name.push('\''),
                '\'' if s[at + 1..].starts_with('!') && !name.is_empty() => return Ok(Some((name, at + 2))),
                '\'' | '[' | ']' | '\n' | '\r' => return Err(BAD_TARGET.into()),
                c => name.push(c),
            }
        }
        return Err(BAD_TARGET.into());
    }
    let tail = s.trim_start_matches(sheet_word);
    if tail.starts_with(':') {
        let operand = &s[..s.floor_char_boundary(s.len().min(512))];
        if operand.split_whitespace().next().and_then(|s| s.split_once('!')).is_some_and(|(prefix, _)| !looks_like_a1(prefix)) {
            return Err("A workbook reference must name one visible sheet, not a multi-sheet span.".into());
        }
    }
    if has_sheet_operand(tail) || (explicit && tail.starts_with('!') && !looks_like_a1(&s[..s.len() - tail.len()])) {
        let end = s.len() - tail.len();
        if end == 0 || end > 256 {
            return Err(BAD_TARGET.into());
        }
        return Ok(Some((s[..end].to_owned(), end + 1)));
    }
    // Do not silently attach the selection (or a range like Q1) when an unquoted sheet
    // name with a space was intended, as in @read Q1 Sales!B3.
    if explicit && tail.starts_with([' ', '\t']) {
        let words = tail.trim_start_matches(|ch| sheet_word(ch) || matches!(ch, ' ' | '\t'));
        if let Some(rest) = words.strip_prefix('!')
            && looks_like_a1(&rest[..token_len(rest)])
        {
            return Err(BAD_TARGET.into());
        }
    }
    Ok(None)
}

fn target_prefix(s: &str, form: ReadForm) -> Result<Option<Target<'_>>, String> {
    let (sheet, start) = sheet_prefix(s, form != ReadForm::Direct)?.map_or((None, 0), |(s, n)| (Some(s), n));
    let rest = &s[start..];
    let n = token_len(rest);
    let address = &rest[..n];
    if rest[n..].chars().next().is_some_and(char::is_alphanumeric) {
        return if form == ReadForm::Direct || (form == ReadForm::Optional && sheet.is_none() && !address.bytes().any(|c| c.is_ascii_digit())) {
            Ok(None)
        } else {
            Err(BAD_TARGET.into())
        };
    }
    // An explicit @read operand with an overlong column is an invalid target, not prose:
    // never silently attach the active selection instead. Direct @handles keep their old grammar.
    let candidate = if form == ReadForm::Optional { a1_shape(address, usize::MAX) } else { looks_like_a1(address) };
    if candidate && !has_sheet_operand(&rest[n..]) {
        if form != ReadForm::Direct && rest[n..].strip_prefix('-').is_some_and(|tail| a1_shape(&tail[..token_len(tail)], usize::MAX)) {
            return Err(BAD_TARGET.into());
        }
        if gridcraft_engine::core::RangeRef::parse(address).is_none() {
            return Err(BAD_TARGET.into());
        }
        Ok(Some(Target { sheet, address, consumed: start + n }))
    } else if form == ReadForm::Required
        || sheet.is_some()
        || (address.contains(':') && (form != ReadForm::Direct || address.bytes().any(|c| c.is_ascii_digit())))
    {
        Err(BAD_TARGET.into())
    } else {
        Ok(None)
    }
}

pub(super) fn quote_sheet(sheet: &str) -> String {
    format!("'{}'", sheet.replace('\'', "''"))
}

enum Reference<'a> {
    Object(&'static str),
    Cells(Target<'a>),
}

impl Reference<'_> {
    fn canonical(self) -> String {
        match self {
            Self::Object(name) => name.to_owned(),
            Self::Cells(target) => {
                let addr = target.address.to_ascii_uppercase();
                match target.sheet {
                    Some(s) => format!("@read:{}!{addr}", quote_sheet(&s)),
                    None => format!("@read:{addr}"),
                }
            }
        }
    }
}

/// Decode a canonical range token for the workbook. Never look up a sheet while parsing;
/// the workbook layer rechecks visibility and range size against the active document.
pub(in super::super) fn read_target(token: &str) -> Result<(Option<String>, String), String> {
    let arg = token.strip_prefix("@read:").or_else(|| token.strip_prefix('@')).ok_or(BAD_TARGET)?;
    let t = target_prefix(arg, ReadForm::Required)?.filter(|t| t.consumed == arg.len()).ok_or(BAD_TARGET)?;
    Ok((t.sheet, t.address.to_ascii_uppercase()))
}

fn explicit_read(after: &str) -> Option<(&str, ReadForm)> {
    if !after.get(..4)?.eq_ignore_ascii_case("read") {
        return None;
    }
    let tail = &after[4..];
    if let Some(s) = tail.strip_prefix(':') {
        Some((s, ReadForm::Required))
    } else if tail.starts_with([' ', '\t']) {
        Some((tail.trim_start_matches([' ', '\t']), ReadForm::Optional))
    } else {
        None
    }
}

/// Returns the source length, including the sigil, without swallowing prose after a bare @read.
fn parse_mention(source: &str) -> Result<Option<(usize, Reference<'_>)>, String> {
    let after = &source[1..];
    if let Some((arg, form)) = explicit_read(after) {
        return Ok(Some(match target_prefix(arg, form)? {
            Some(target) => (source.len() - arg.len() + target.consumed, Reference::Cells(target)),
            None => ("@read".len(), Reference::Object("@read")),
        }));
    }
    let end = 1 + token_len(after);
    let named = MENTIONS.iter().copied().find(|name| source[..end].eq_ignore_ascii_case(name));
    // A sheet qualifier (e.g. "@cell.archive!B2") takes precedence over an object name.
    if let Some(name) = named
        && !starts_qualified(after)
        && !source[end..].chars().next().is_some_and(char::is_alphanumeric)
    {
        return Ok(Some((end, Reference::Object(name))));
    }
    Ok(target_prefix(after, ReadForm::Direct)?.map(|target| (1 + target.consumed, Reference::Cells(target))))
}

/// Both the editor and submission consume this scan. Source spans are UTF-8 byte offsets;
/// every occurrence has its own span even when several spellings refer to the same attachment.
fn scan(text: &str) -> impl Iterator<Item = Result<(Range<usize>, Reference<'_>), String>> {
    let mut candidates = Vec::new();
    craft_ai_agents::wingman::reference_tokens(text, |span| candidates.push(span.start));
    let mut candidates = candidates.into_iter();
    let mut consumed = 0;
    std::iter::from_fn(move || {
        for start in candidates.by_ref() {
            if start < consumed || !boundary(&text[..start]) {
                continue;
            }
            match parse_mention(&text[start..]) {
                Ok(Some((len, reference))) => {
                    consumed = start + len;
                    return Some(Ok((start..consumed, reference)));
                }
                Ok(None) => {}
                Err(err) => return Some(Err(err)),
            }
        }
        None
    })
}

pub(in super::super) fn mention_spans(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    scan(text).filter_map(|item| item.ok().map(|(span, _)| span))
}

/// Capture each referenced workbook object once. A bare @read attaches the selection.
pub(in super::super) fn mentions(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for item in scan(text) {
        let (_, reference) = item?;
        let tag = reference.canonical();
        if !out.iter().any(|existing| existing.eq_ignore_ascii_case(&tag)) {
            if out.len() == 8 {
                return Err("Attach up to eight workbook references per message.".into());
            }
            out.push(tag);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_spellings_paint_the_typed_text_and_share_attachments() {
        let text = "🧮 (@b2:D8), @read:B2:d8, @read B2:D8; @Période!$c$3:e4 or @READ:'Période'!$C$3:E4; @'Q1 Sales'' East'!A1.";
        let spans: Vec<_> = mention_spans(text).map(|r| &text[r]).collect();
        assert_eq!(spans, ["@b2:D8", "@read:B2:d8", "@read B2:D8", "@Période!$c$3:e4", "@READ:'Période'!$C$3:E4", "@'Q1 Sales'' East'!A1"]);
        let objects = mentions(text).unwrap();
        assert_eq!(objects, ["@read:B2:D8", "@read:'Période'!$C$3:E4", "@read:'Q1 Sales'' East'!A1"]);
        assert_eq!(read_target(&objects[2]).unwrap(), (Some("Q1 Sales' East".into()), "A1".into()));
    }

    #[test]
    fn prose_code_and_email_do_not_become_attachments() {
        let text = "@read   this report from user@A1: `@Data!A1`\n> ~~~\n> @'Q 1'!B2:D3\n> ~~~\n@cell on Sheet1!B2, @selection!";
        assert_eq!(mention_spans(text).map(|r| &text[r]).collect::<Vec<_>>(), ["@read", "@cell", "@selection"]);
        assert_eq!(mentions(text).unwrap(), ["@read", "@cell", "@selection"]);
    }

    #[test]
    fn indented_and_list_nested_code_are_not_attachments() {
        let text = "    @sheet\n\n- sample\n\n  ~~~\n  @selection\n  ~~~\n\n@cell";
        assert_eq!(mentions(text).unwrap(), ["@cell"]);
        assert!(in_code(text, text.find("@selection").unwrap()));
        assert!(!in_code(text, text.find("@cell").unwrap()));
    }

    #[test]
    fn invalid_targets_do_not_paint_or_fall_back_to_the_selection() {
        for bad in [
            "@read:",
            "@read B:D",
            "@read 2:8",
            "@read:Q1 Sales!B2",
            "@B2:D",
            "@Sales!B2:D3:E4",
            "@'Q1 Sales'!",
            "@[External]Data!A1",
            "@read XFE1",
            "@read AAAA1",
            "@read B2-D8",
            "@read A1:$AAAA$4",
            "@read North:South!B2",
        ] {
            let text = format!("{bad}, then @C3");
            assert!(mentions(&text).is_err(), "{bad}");
            assert_eq!(mention_spans(&text).map(|r| &text[r]).collect::<Vec<_>>(), ["@C3"], "{bad}");
        }
        assert_eq!(mentions("Ask @user123 to @read").unwrap(), ["@read"]);
        assert_eq!(mentions("[open](@A1) [@B2](https://example.org) {\"@C3\"}").unwrap(), ["@read:B2", "@read:C3"]);
        assert_eq!(mentions("@read the totals in column 1").unwrap(), ["@read"]);
        assert_eq!(mentions("@read résumé of these numbers").unwrap(), ["@read"]);
        assert!(mentions("@read B2é").is_err());
        assert!(mentions("@selectioné and @B2é").unwrap().is_empty());
    }

    #[test]
    fn direct_references_do_not_consume_prose_or_sentence_punctuation() {
        let text = "Compare @A1 with Sheet2!B2. Check @Data!B2:D8! Then (@A1!), @cell! Ignore @nobody! @read A1:B2!";
        assert_eq!(mention_spans(text).map(|r| &text[r]).collect::<Vec<_>>(), ["@A1", "@Data!B2:D8", "@A1", "@cell", "@read A1:B2"]);
        assert_eq!(mentions(text).unwrap(), ["@read:A1", "@read:'Data'!B2:D8", "@cell", "@read:A1:B2"]);
        assert!(mentions("@read Q1 Sales!B2").is_err());
        assert!(mentions("@Data!B2!C4").is_err());
    }
}
