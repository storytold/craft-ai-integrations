/// Some local chat templates return a leading tagged block inside the answer instead of
/// a separate field. Interpret it only for display, never inside prose or a code example.
pub fn assistant_parts<'a>(thinking: &'a str, content: &'a str, finished: bool) -> (&'a str, &'a str) {
    if !thinking.is_empty() {
        return (thinking, content);
    }
    let leading = content.trim_start();
    if let Some(block) = leading.strip_prefix("<think>") {
        if let Some((thought, answer)) = block.split_once("</think>") {
            return (thought.trim(), answer.trim_start_matches(['\r', '\n']));
        }
        return (block, "");
    } else if !finished && !leading.is_empty() && "<think>".starts_with(leading) {
        return (thinking, "");
    }
    (thinking, content)
}

/// Borrow the original code, including indentation and line endings, for the clipboard.
/// Only a matching fence with no trailing text can close a block.
pub fn message_parts<'a>(text: &'a str, emit: impl FnMut(Option<&'a str>, usize, &'a str, bool)) {
    preview_parts(text, text.len(), emit);
}

/// A visible fence keeps its complete body for copying. Once past it, skip the
/// invisible suffix rather than scanning the rest of the message on repaint.
pub(super) fn preview_parts<'a>(text: &'a str, end: usize, mut emit: impl FnMut(Option<&'a str>, usize, &'a str, bool)) {
    render_parts(text, end, |language, start, original, _, closed| emit(language, start, original, closed));
}

pub(super) fn render_parts<'a>(text: &'a str, end: usize, mut emit: impl FnMut(Option<&'a str>, usize, &'a str, &str, bool)) {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
    let end = end.min(text.len());
    let mut at = 0;
    let mut block = None;
    let mut parsed = String::new();
    let normalized = super::references::normalized_source(text);
    for (event, range) in Parser::new(&normalized).into_offset_iter() {
        if block.is_none() && range.start >= end {
            break;
        }
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                if at < range.start {
                    emit(None, at, &text[at..range.start.min(end)], &text[at..range.start.min(end)], true);
                }
                let line = &text[range.clone()];
                let stop = line.find(['\r', '\n']).unwrap_or(line.len());
                let mark = line.as_bytes()[0];
                let count = line.bytes().take_while(|b| *b == mark).count();
                let language = line[count..stop].split_whitespace().next().unwrap_or("");
                let mut body = range.start + stop;
                if text.as_bytes().get(body) == Some(&b'\r') {
                    body += 1;
                }
                if text.as_bytes().get(body) == Some(&b'\n') {
                    body += 1;
                }
                block = Some((range, body, body, language, mark, count));
                parsed.clear();
            }
            Event::Text(value) => {
                if let Some((_, _, last, _, _, _)) = &mut block {
                    *last = range.end;
                    parsed.push_str(&value);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((range, body, last, language, mark, count)) = block.take() {
                    let suffix = text[last..range.end].trim_start_matches(|c: char| c.is_whitespace() || c == '>');
                    let closed = suffix.bytes().take_while(|b| *b == mark).count() >= count;
                    emit(Some(language), body, &text[body..last], &parsed, closed);
                    at = range.end;
                    if closed {
                        if text.as_bytes().get(at) == Some(&b'\r') {
                            at += 1;
                        }
                        if text.as_bytes().get(at) == Some(&b'\n') {
                            at += 1;
                        }
                    }
                    if at >= end {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    if at < end {
        emit(None, at, &text[at..end], &text[at..end], true);
    }
}

#[cfg(test)]
mod tests {
    use super::preview_parts;

    #[test]
    fn container_previews_use_parsed_code_but_copy_keeps_original_bytes() {
        let text = "> ```mermaid\n> graph TD\n> A --> B\n> ```\n";
        let mut found = false;
        super::render_parts(text, text.len(), |language, _, original, parsed, closed| {
            if language == Some("mermaid") {
                assert!(closed);
                assert!(original.contains("> graph TD"));
                assert_eq!(parsed, "graph TD\nA --> B\n");
                found = true;
            }
        });
        assert!(found);
    }

    #[test]
    fn list_container_fences_do_not_consume_the_following_paragraph() {
        let text = "- ```rust\n  let x = 1;\n  ```\n\nFollowing prose.\n";
        let mut parts = Vec::new();
        preview_parts(text, text.len(), |lang, _, body, closed| parts.push((lang, body, closed)));
        assert!(parts.iter().any(|(lang, body, closed)| *lang == Some("rust") && body.contains("let x = 1;") && *closed));
        assert!(parts.iter().any(|(lang, body, _)| lang.is_none() && body.contains("Following prose.")));
        assert!(parts.iter().all(|(lang, body, _)| lang.is_none() || !body.contains("Following prose.")));
    }

    #[test]
    fn final_prose_line_stops_at_the_preview_boundary() {
        let mut seen = Vec::new();
        preview_parts("single paragraph", 6, |lang, _, body, _| seen.push((lang, body)));
        assert_eq!(seen, [(None, "single")]);
    }

    #[test]
    fn visible_fence_keeps_copy_bytes_beyond_the_preview() {
        let text = "before\n~~~rust\r\none\r\ntwo\r\n~~~\nnot visible\n~~~\nmore\n~~~";
        let limit = text.find("two").unwrap();
        let mut seen = Vec::new();
        preview_parts(text, limit, |language, _, part, closed| seen.push((language, part, closed)));
        assert_eq!(seen, [(None, "before\n", true), (Some("rust"), "one\r\ntwo\r\n", true)]);
    }

    #[test]
    fn carriage_return_fences_preserve_original_clipboard_bytes() {
        let text = "before\r```rust\rone\rtwo\r```\rafter";
        let mut seen = Vec::new();
        preview_parts(text, text.len(), |language, _, part, closed| seen.push((language, part, closed)));
        assert_eq!(seen, [(None, "before\r", true), (Some("rust"), "one\rtwo\r", true), (None, "after", true)]);
    }
}
