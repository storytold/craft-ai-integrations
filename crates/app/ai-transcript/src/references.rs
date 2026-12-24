use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

/// Normalize standalone carriage returns without changing any UTF-8 byte offsets.
pub(super) fn normalized_source(text: &str) -> std::borrow::Cow<'_, str> {
    if !text
        .as_bytes()
        .iter()
        .enumerate()
        .any(|(i, b)| *b == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n'))
    {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut bytes = text.as_bytes().to_vec();
    for i in 0..bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n') {
            bytes[i] = b'\n';
        }
    }
    std::borrow::Cow::Owned(String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned()))
}

/// Original byte ranges that Markdown renders as code, including code in lists or quotes.
pub fn markdown_code_ranges(text: &str) -> Vec<Range<usize>> {
    Parser::new(&normalized_source(text))
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Code(_)).then_some(range)
        })
        .collect()
}

/// Visit explicit references in prose; a bare @ is useful for completion.
pub fn reference_tokens(text: &str, mut visit: impl FnMut(Range<usize>)) {
    if !text.contains('@') {
        return;
    }
    let mut ranges = Vec::new();
    let mut labels = Vec::new();
    let mut emphasis = Vec::new();
    for (event, range) in
        Parser::new_ext(&normalized_source(text), Options::ENABLE_STRIKETHROUGH).into_offset_iter()
    {
        match event {
            Event::Start(Tag::CodeBlock(_)) | Event::Code(_) => ranges.push(range),
            Event::Text(_) => labels.push(range),
            Event::Start(Tag::Emphasis) => emphasis.push(range.start + 1),
            Event::Start(Tag::Strong | Tag::Strikethrough) => emphasis.push(range.start + 2),
            _ => {}
        }
    }
    ranges.sort_unstable_by_key(|r| r.start);
    labels.sort_unstable_by_key(|r| r.start);
    emphasis.sort_unstable();
    let mut code = ranges.iter().peekable();
    let mut visible = labels.iter().peekable();
    for (at, _) in text.match_indices('@') {
        while code.next_if(|range| range.end <= at).is_some() {}
        while visible.next_if(|range| range.end <= at).is_some() {}
        if code.peek().is_some_and(|r| r.contains(&at))
            || !visible.peek().is_some_and(|r| r.contains(&at))
            || !(emphasis.binary_search(&at).is_ok() || boundary(&text[..at]))
        {
            continue;
        }
        let end = (at
            + 1
            + text[at + 1..]
                .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-'))
                .unwrap_or(text.len() - at - 1))
        .min(visible.peek().map_or(text.len(), |r| r.end));
        if text[end..]
            .strip_prefix('.')
            .and_then(|s| s.chars().next())
            .is_some_and(char::is_alphanumeric)
        {
            continue;
        }
        visit(at..end);
    }
}

fn boundary(prefix: &str) -> bool {
    let mut chars = prefix.chars().rev();
    match chars.next() {
        None => true,
        Some(c) if c.is_whitespace() || matches!(c, '(' | '[') => true,
        Some('{' | '`' | '"' | '\'' | '“' | '‘') => chars
            .next()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | ':' | ',' | ';')),
        _ => false,
    }
}

pub use reference_tokens as tokens;

pub fn matching<'a>(text: &str, refs: &'a [&str], mut visit: impl FnMut(Range<usize>, &'a str)) {
    tokens(text, |range| {
        let name = &text[range.start + 1..range.end];
        if let Some(&entry) = refs.iter().find(|r| r.trim_start_matches('@') == name) {
            visit(range, entry);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn email_punctuation_is_not_an_explicit_context_request() {
        let text = "Contact user_@selection.test, user*@selection.test, user'@selection or user{@selection; use **@selection**, _@document_, ~~@selection~~ and (@selection).";
        let mut found = Vec::new();
        super::reference_tokens(text, |range| found.push(&text[range]));
        assert_eq!(
            found,
            ["@selection", "@document", "@selection", "@selection"]
        );
    }

    #[test]
    fn code_in_containers_is_not_an_attachment_and_paragraphs_are_independent() {
        let text = "> ```\n> @hidden\n> ```\n\n    @indented\n\n- `@inline`\n\na lone `\n\nUse @selection.\n\nAnother `";
        let mut found = Vec::new();
        super::reference_tokens(text, |range| found.push(&text[range]));
        assert_eq!(found, ["@selection"]);
    }

    #[test]
    fn link_destinations_do_not_attach_context_but_visible_labels_can() {
        let text = "[open](@selection) [@document](https://example.org) ![photo](@image)\n\n[open @document][ref]\n\n[ref]: @selection\n[unused]: @image\n";
        let mut found = Vec::new();
        super::reference_tokens(text, |r| found.push(&text[r]));
        assert_eq!(found, ["@document", "@document"]);
    }
}
