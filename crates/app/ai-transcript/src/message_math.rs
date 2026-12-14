//! Locate matched math delimiters in prose. Ranges are byte offsets into the untouched message.
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::ops::Range;

fn opaque_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut links = Vec::new();
    for (event, range) in
        Parser::new(&super::references::normalized_source(text)).into_offset_iter()
    {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => ranges.push(range),
            Event::Code(_) => {
                if text.as_bytes().get(range.start.wrapping_sub(1)) != Some(&b'$')
                    || text.as_bytes().get(range.end) != Some(&b'$')
                {
                    ranges.push(range.clone());
                }
                if let Some((_, end)) = links.last_mut() {
                    *end = range.end;
                }
            }
            Event::Start(Tag::Link { .. }) => links.push((range.clone(), range.start)),
            Event::Text(_) => {
                if let Some((_, end)) = links.last_mut() {
                    *end = range.end;
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((range, end)) = links.pop() {
                    ranges.push(end..range.end);
                }
            }
            _ => {}
        }
    }
    ranges.sort_unstable_by_key(|range| range.start);
    ranges
}

#[derive(Debug, PartialEq, Eq)]
pub struct Span {
    pub outer: Range<usize>,
    pub body: Range<usize>,
    pub display: bool,
}

#[derive(Clone, Copy)]
enum Delimiter {
    Dollar,
    CodeDollar,
    DoubleDollar,
    Parenthesis,
    Bracket,
    Equation,
    EquationStar,
}

impl Delimiter {
    fn display(self) -> bool {
        matches!(
            self,
            Self::DoubleDollar | Self::Bracket | Self::Equation | Self::EquationStar
        )
    }

    fn close(self) -> &'static [u8] {
        match self {
            Self::Dollar => b"$",
            Self::CodeDollar => b"`$",
            Self::DoubleDollar => b"$$",
            Self::Parenthesis => br"\)",
            Self::Bracket => br"\]",
            Self::Equation => br"\end{equation}",
            Self::EquationStar => br"\end{equation*}",
        }
    }
}

pub fn spans(text: &str, limit: usize, offset: usize, refs: &[Range<usize>]) -> Vec<Span> {
    if limit == 0 || !text.contains(['$', '\\']) {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut pending: Option<(Delimiter, usize, usize)> = None;
    let opaque = opaque_ranges(text);
    let mut opaque = opaque.iter().peekable();
    let mut i = 0;
    let mut reference = refs.partition_point(|s| s.end <= offset);
    while i < bytes.len() && found.len() < limit {
        while opaque.next_if(|range| range.end <= i).is_some() {}
        if let Some(range) = opaque.peek().filter(|range| range.contains(&i)) {
            pending = None;
            i = range.end;
            continue;
        }
        if let Some(s) = refs.get(reference) {
            if s.end <= offset + i {
                reference += 1;
                continue;
            }
            if s.start <= offset + i {
                // A quoted sheet name can contain math delimiters. Workbook references are opaque.
                pending = None;
                i = (s.end - offset).min(bytes.len());
                reference += 1;
                continue;
            }
        }
        let rest = &bytes[i..];
        if let Some((kind, start, body)) = pending {
            let close = kind.close();
            let price_then_opener = bytes[body].is_ascii_digit()
                && rest[0] == b'$'
                && rest.get(1).is_some_and(|b| !b.is_ascii_whitespace())
                && (rest.starts_with(b"$$")
                    || matches!(bytes[i - 1], b'(' | b'[' | b'{' | b'*' | b'_' | b'~'));
            if matches!(kind, Delimiter::Dollar)
                && (price_then_opener
                    || rest.starts_with(br"\(")
                    || rest.starts_with(br"\[")
                    || rest.starts_with(br"\begin{equation"))
            {
                // A tentative single dollar (often a price) must not swallow a later, explicit
                // math opener. Reconsider this very byte below; leave the earlier text literal.
                pending = None;
            } else if rest.starts_with(close) {
                // A dollar following whitespace or introducing a price is not a closing delimiter.
                if i > body
                    && (!matches!(kind, Delimiter::Dollar)
                        || (!bytes[i - 1].is_ascii_whitespace()
                            && !rest.get(1).is_some_and(u8::is_ascii_digit)))
                {
                    found.push(Span {
                        outer: start..i + close.len(),
                        body: body..i,
                        display: kind.display(),
                    });
                    i += close.len();
                    pending = None;
                    continue;
                }
                pending = None;
            } else if !kind.display()
                && (rest[0] == b'\n' || (rest[0] == b'`' && !matches!(kind, Delimiter::CodeDollar)))
            {
                pending = None;
            } else {
                i += if rest[0] == b'\\' && rest.get(1).is_some_and(|b| b.is_ascii_punctuation()) {
                    2
                } else {
                    1
                };
                continue;
            }
        }
        if rest[0] == b'`' {
            let n = rest.iter().take_while(|&&b| b == b'`').count();
            i += n;
        } else {
            let (kind, width) = opening(bytes, i);
            pending = kind.map(|kind| (kind, i, i + width));
            i += width;
        }
    }
    found
}

/// Return the delimiter and bytes consumed. Cell references and escapes are literal.
fn opening(bytes: &[u8], i: usize) -> (Option<Delimiter>, usize) {
    let rest = &bytes[i..];
    if rest.starts_with(b"$$") {
        (Some(Delimiter::DoubleDollar), 2)
    } else if rest.starts_with(b"$`") {
        (Some(Delimiter::CodeDollar), 2)
    } else if rest.starts_with(br"\[") {
        (Some(Delimiter::Bracket), 2)
    } else if rest.starts_with(br"\(") {
        (Some(Delimiter::Parenthesis), 2)
    } else if rest.starts_with(br"\begin{equation}") {
        (Some(Delimiter::Equation), br"\begin{equation}".len())
    } else if rest.starts_with(br"\begin{equation*}") {
        (Some(Delimiter::EquationStar), br"\begin{equation*}".len())
    } else if rest[0] == b'$' && rest.get(1).is_some_and(|b| !b.is_ascii_whitespace()) {
        // The dollar can also be in the middle of a mixed address, e.g. B$1:$C2.
        if i > 0 && bytes[i - 1].is_ascii_alphabetic() && rest[1].is_ascii_digit() {
            let digits = rest[1..].iter().take_while(|b| b.is_ascii_digit()).count();
            if rest.get(1 + digits) != Some(&b'$') {
                return (None, 1 + digits);
            }
        }
        // In a spreadsheet chat, $AB$12 and $AB1:$CD2 must remain addresses.
        let col = rest[1..]
            .iter()
            .take_while(|b| b.is_ascii_alphabetic())
            .count();
        if (1..=3).contains(&col) {
            let row = 1 + col + usize::from(rest.get(1 + col) == Some(&b'$'));
            let digits = rest[row..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let tail = &rest[row + digits..];
            // A plain $x2 also starts a valid equation such as "$x2 + 1$".
            // Claim it as a cell only on an explicit row marker or a range/operator boundary.
            let address = row == col + 2
                || tail.starts_with(b":")
                || (tail.first().is_some_and(u8::is_ascii_punctuation)
                    && tail.get(1) == Some(&b'$')
                    && starts_cell(&tail[2..]));
            if digits > 0 && address {
                return (None, row + digits);
            }
        }
        (Some(Delimiter::Dollar), 1)
    } else {
        let escaped = rest[0] == b'\\' && rest.get(1).is_some_and(u8::is_ascii_punctuation);
        (None, 1 + usize::from(escaped))
    }
}

fn starts_cell(text: &[u8]) -> bool {
    let col = text.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    (1..=3).contains(&col)
        && matches!(
            text.get(col + usize::from(text.get(col) == Some(&b'$'))),
            Some(b'1'..=b'9')
        )
}

#[cfg(test)]
mod tests {
    use super::spans;

    #[test]
    fn equation_environments_must_match_and_stay_literal_in_code() {
        let text =
            r"Cost $5. \begin{equation*}πr^2\end{equation*} and `\begin{equation}y\end{equation}`";
        let spans_found = spans(text, 2, 0, &[]);
        assert_eq!(spans_found.len(), 1);
        assert_eq!(&text[spans_found[0].body.clone()], "πr^2");
        assert!(spans_found[0].display);
        assert!(spans(r"\begin{equation}y\end{equation*}", 1, 0, &[]).is_empty());
    }

    #[test]
    fn math_does_not_consume_cell_references_currency_or_literal_code() {
        let text =
            r#"@$AB$12 costs $5 to $10; `$x$` and \$9. Read $x^2$, $`a_b`$, \(β\) and \[β^2\]."#;
        let math: Vec<_> = spans(text, 32, 0, &[])
            .into_iter()
            .map(|s| (&text[s.body], s.display))
            .collect();
        assert_eq!(
            math,
            [("x^2", false), ("a_b", false), ("β", false), ("β^2", true)]
        );
    }

    #[test]
    fn mixed_addresses_and_quoted_sheet_names_are_literal() {
        let text = r#"Inspect $A1:$B2, B$1:$C2 and @'$α$ sales'!$C4; then use $x2 + 1$."#;
        let start = text.find('@').unwrap();
        let end = text.find(';').unwrap();
        let spans = spans(text, 32, 0, std::slice::from_ref(&(start..end)));
        assert_eq!(spans.len(), 1);
        assert_eq!(&text[spans[0].body.clone()], "x2 + 1");
    }

    #[test]
    fn factorial_at_the_end_of_a_formula_is_not_a_cell_reference() {
        let text = "$A1:$B2 and $A1+$B2, then $x2!$.";
        let found = spans(text, 8, 0, &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].body.clone()], "x2!");
    }

    #[test]
    fn prices_leave_explicit_math_visible_and_paired_numeric_dollars_still_render() {
        let mixed = "Cost $5 ($x^2$). Cost $5; use **$$x$$**. Cost $5, then **$x$**.";
        let matches: Vec<_> = spans(mixed, 8, 0, &[])
            .into_iter()
            .map(|s| (&mixed[s.body], s.display))
            .collect();
        assert_eq!(matches, [("x^2", false), ("x", true), ("x", false)]);
        let text = r"Cost $5.00, compute \(x+1\); cost $10, compare \[y^2\]; then $2$ and $2 + 3$.";
        let math: Vec<_> = spans(text, 32, 0, &[])
            .into_iter()
            .map(|s| (&text[s.body], s.display))
            .collect();
        assert_eq!(
            math,
            [
                ("x+1", false),
                ("y^2", true),
                ("2", false),
                ("2 + 3", false)
            ]
        );
    }

    #[test]
    fn unmatched_ticks_and_link_destinations_follow_markdown_ranges() {
        let text =
            "A lone `\n\nRender $x$ and [a $y$](https://example.org/$hidden$), not `$code$`.";
        assert_eq!(
            spans(text, 32, 0, &[])
                .into_iter()
                .map(|s| &text[s.body])
                .collect::<Vec<_>>(),
            ["x", "y"]
        );
    }

    #[test]
    fn a_partial_display_stays_literal_and_math_collection_is_bounded() {
        let text = "$$\r\nx + y\r\n$$\r\n$z$ and $$partial";
        let math = spans(text, 1, 0, &[]);
        assert_eq!(&text[math[0].outer.clone()], "$$\r\nx + y\r\n$$");
        assert_eq!(spans(text, 32, 0, &[]).len(), 2);
    }
}
