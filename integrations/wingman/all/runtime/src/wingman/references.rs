use pulldown_cmark::{Event, Parser, Tag};
use std::ops::Range;

/// Original byte ranges that Markdown renders as code, including code in lists or quotes.
pub fn markdown_code_ranges(text: &str) -> Vec<Range<usize>> {
    Parser::new(text)
        .into_offset_iter()
        .filter_map(|(event, range)| matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Code(_)).then_some(range))
        .collect()
}

/// Visit explicit references in prose; a bare @ is useful for completion.
pub fn reference_tokens(text: &str, mut visit: impl FnMut(Range<usize>)) {
    if !text.contains('@') {
        return;
    }
    let mut ranges = Vec::new();
    let mut labels = Vec::new();
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) | Event::Code(_) => ranges.push(range),
            Event::Text(_) => labels.push(range),
            _ => {}
        }
    }
    ranges.sort_unstable_by_key(|r| r.start);
    labels.sort_unstable_by_key(|r| r.start);
    let mut code = ranges.iter().peekable();
    let mut visible = labels.iter().peekable();
    for (at, _) in text.match_indices('@') {
        while code.next_if(|range| range.end <= at).is_some() {}
        while visible.next_if(|range| range.end <= at).is_some() {}
        if code.peek().is_some_and(|r| r.contains(&at))
            || !visible.peek().is_some_and(|r| r.contains(&at))
            || !text[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '`' | '"' | '\'' | '“' | '‘'))
        {
            continue;
        }
        let end = at + 1 + text[at + 1..].find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-')).unwrap_or(text.len() - at - 1);
        visit(at..end);
    }
}

pub(super) use reference_tokens as tokens;

pub(super) fn matching<'a>(text: &str, refs: &'a [&str], mut visit: impl FnMut(Range<usize>, &'a str)) {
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
    fn code_in_containers_is_not_an_attachment_and_paragraphs_are_independent() {
        let text = "> ```\n> @hidden\n> ```\n\n    @indented\n\n- `@inline`\n\na lone `\n\nUse @selection.\n\nAnother `";
        let mut found = Vec::new();
        super::reference_tokens(text, |range| found.push(&text[range]));
        assert_eq!(found, ["@selection"]);
    }

    #[test]
    fn link_destinations_do_not_attach_context_but_visible_labels_can() {
        let text =
            "[open](@selection) [@document](https://example.org) ![photo](@image)\n\n[open @document][ref]\n\n[ref]: @selection\n[unused]: @image\n";
        let mut found = Vec::new();
        super::reference_tokens(text, |r| found.push(&text[r]));
        assert_eq!(found, ["@document", "@document"]);
    }
}
