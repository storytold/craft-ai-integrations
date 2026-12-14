//! Provider-independent transcript parsing. No UI state, network access, or message ownership.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod message_math;
pub mod references;

/// Some local chat templates return a leading tagged block inside the answer instead of
/// a separate field. Interpret it only for display, never inside prose or a code example.
pub fn assistant_parts<'a>(
    thinking: &'a str,
    content: &'a str,
    finished: bool,
) -> (&'a str, &'a str) {
    let leading = content.trim_start();
    if let Some(block) = leading.strip_prefix("<think>") {
        if let Some((thought, answer)) = block.split_once("</think>") {
            if !thinking.is_empty() && thinking.trim() != thought.trim() {
                return (thinking, content);
            }
            let thought = if thinking.is_empty() {
                thought.trim()
            } else {
                thinking
            };
            return (thought, answer.trim_start_matches(['\r', '\n']));
        }
        return if thinking.is_empty() {
            (block, "")
        } else {
            (thinking, content)
        };
    } else if thinking.is_empty()
        && !finished
        && !leading.is_empty()
        && "<think>".starts_with(leading)
    {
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
fn preview_parts<'a>(
    text: &'a str,
    end: usize,
    mut emit: impl FnMut(Option<&'a str>, usize, &'a str, bool),
) {
    render_parts(text, end, |part| match part {
        Block::Prose { start, text } => emit(None, start, text, true),
        Block::Code(code) => emit(Some(code.language), code.start, code.body, code.closed),
    });
}

/// Prose borrows its source; the rendered form of a fence is scoped to one visit.
pub enum Block<'a, 'view> {
    Prose { start: usize, text: &'a str },
    Code(Fence<'a, 'view>),
}

pub struct Fence<'a, 'view> {
    pub start: usize,
    pub language: &'a str,
    pub body: &'a str,
    pub rendered: &'view str,
    pub closed: bool,
}

/// Visit blocks through a byte limit. Keep a visible fence intact for copying.
pub fn render_parts<'a>(text: &'a str, end: usize, mut emit: impl FnMut(Block<'a, '_>)) {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
    let mut end = end.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 {
        return;
    }
    // Most frames have only prose. No Markdown event traversal or suffix scan needed.
    let prefix = &text[..end];
    let split_marker = end < text.len() && prefix.ends_with(['`', '~']);
    if !split_marker && !prefix.contains("```") && !prefix.contains("~~~") {
        emit(Block::Prose {
            start: 0,
            text: &text[..end],
        });
        return;
    }
    let mut at = 0;
    let mut block = None;
    let mut parsed: Option<String> = None;
    let normalized = references::normalized_source(text);
    for (event, range) in Parser::new(&normalized).into_offset_iter() {
        if block.is_none() && range.start >= end {
            break;
        }
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                if at < range.start {
                    emit(Block::Prose {
                        start: at,
                        text: &text[at..range.start.min(end)],
                    });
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
                parsed = None;
            }
            Event::Text(value) => {
                if let Some((_, body, last, _, _, _)) = &mut block {
                    // Plain fences already have the desired layout. Only materialize
                    // text if Markdown strips a prefix or normalizes a line ending.
                    if parsed.is_some()
                        || *last != range.start
                        || &text[range.clone()] != value.as_ref()
                    {
                        parsed
                            .get_or_insert_with(|| text[*body..*last].to_owned())
                            .push_str(&value);
                    }
                    *last = range.end;
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((range, body, last, language, mark, count)) = block.take() {
                    let suffix = text[last..range.end]
                        .trim_start_matches(|c: char| c.is_whitespace() || c == '>');
                    let closed = suffix.bytes().take_while(|b| *b == mark).count() >= count;
                    emit(Block::Code(Fence {
                        language,
                        start: body,
                        body: &text[body..last],
                        rendered: parsed.as_deref().unwrap_or(&text[body..last]),
                        closed,
                    }));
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
        emit(Block::Prose {
            start: at,
            text: &text[at..end],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::preview_parts;

    #[test]
    fn plain_fences_borrow_the_original_body_and_only_normalize_when_needed() {
        for newline in ["\n", "\r\n"] {
            let text = ["~~~tex", "x = 1", "y = 2", "~~~"].join(newline);
            let mut count = 0;
            super::render_parts(&text, text.len(), |part| {
                if let super::Block::Code(fence) = part {
                    count += 1;
                    assert_eq!(fence.rendered, "x = 1\ny = 2\n");
                    assert_eq!(fence.body, format!("x = 1{newline}y = 2{newline}"));
                    if newline == "\n" {
                        assert_eq!(fence.body.as_ptr(), fence.rendered.as_ptr());
                    }
                }
            });
            assert_eq!(count, 1);
        }
    }

    #[test]
    fn container_previews_use_parsed_code_but_copy_keeps_original_bytes() {
        let text = "> ```mermaid\n> graph TD\n> A --> B\n> ```\n";
        let mut found = false;
        super::render_parts(text, text.len(), |part| {
            if let super::Block::Code(super::Fence {
                language: "mermaid",
                body: original,
                rendered: parsed,
                closed,
                ..
            }) = part
            {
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
        preview_parts(text, text.len(), |lang, _, body, closed| {
            parts.push((lang, body, closed))
        });
        assert!(
            parts
                .iter()
                .any(|(lang, body, closed)| *lang == Some("rust")
                    && body.contains("let x = 1;")
                    && *closed)
        );
        assert!(
            parts
                .iter()
                .any(|(lang, body, _)| lang.is_none() && body.contains("Following prose."))
        );
        assert!(
            parts
                .iter()
                .all(|(lang, body, _)| lang.is_none() || !body.contains("Following prose."))
        );
    }

    #[test]
    fn every_byte_limit_preserves_complete_scalars_and_original_offsets() {
        for text in ["한글 🌊", "α\n~~~rs\nδ\n~~~\n🦀"] {
            for end in 0..=text.len() {
                preview_parts(text, end, |language, offset, part, _| {
                    assert_eq!(text.get(offset..offset + part.len()), Some(part));
                    assert!(language.is_some() || offset + part.len() <= end);
                });
            }
        }
    }

    #[test]
    fn final_prose_line_stops_at_the_preview_boundary() {
        let mut seen = Vec::new();
        preview_parts("single paragraph", 6, |lang, _, body, _| {
            seen.push((lang, body))
        });
        assert_eq!(seen, [(None, "single")]);
    }

    #[test]
    fn visible_fence_keeps_copy_bytes_beyond_the_preview() {
        let text = "before\n~~~rust\r\none\r\ntwo\r\n~~~\nnot visible\n~~~\nmore\n~~~";
        let limit = text.find("two").unwrap();
        let mut seen = Vec::new();
        preview_parts(text, limit, |language, _, part, closed| {
            seen.push((language, part, closed))
        });
        assert_eq!(
            seen,
            [
                (None, "before\n", true),
                (Some("rust"), "one\r\ntwo\r\n", true)
            ]
        );
    }

    #[test]
    fn carriage_return_fences_preserve_original_clipboard_bytes() {
        let text = "before\r```rust\rone\rtwo\r```\rafter";
        let mut seen = Vec::new();
        preview_parts(text, text.len(), |language, _, part, closed| {
            seen.push((language, part, closed))
        });
        assert_eq!(
            seen,
            [
                (None, "before\r", true),
                (Some("rust"), "one\rtwo\r", true),
                (None, "after", true)
            ]
        );
    }
}
