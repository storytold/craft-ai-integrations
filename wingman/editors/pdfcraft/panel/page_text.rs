const LINE_LIMIT: usize = 32;
const CHAR_LIMIT: usize = 2048;

pub(super) struct Chunk<'a> {
    pub lines: Vec<&'a str>,
    pub total: usize,
    pub next: Option<(usize, usize)>,
}

pub(super) fn read(text: &str, start: usize, start_char: usize) -> Result<Chunk<'_>, &'static str> {
    let total = text.lines().count();
    let mut chunk = Chunk { lines: Vec::new(), total, next: None };
    let mut bytes_left = 48 * 1024;
    for (index, line) in text.lines().enumerate().skip(start).take(LINE_LIMIT) {
        let offset = if index == start { start_char } else { 0 };
        let rest = if offset == 0 {
            line
        } else {
            let (byte, _) = line.char_indices().nth(offset).ok_or("Character offset is outside the selected line")?;
            &line[byte..]
        };
        let mut taken = 0;
        let mut end = rest.len();
        bytes_left -= 3; // JSON string quotes and the array separator.
        for (byte, ch) in rest.char_indices() {
            let cost = match ch {
                '"' | '\\' | '\t' | '\r' | '\n' | '\u{8}' | '\u{c}' => 2,
                '\0'..='\u{1f}' => 6,
                _ => ch.len_utf8(),
            };
            if taken == CHAR_LIMIT || cost > bytes_left {
                end = byte;
                break;
            }
            taken += 1;
            bytes_left -= cost;
        }
        if end < rest.len() {
            chunk.lines.push(&rest[..end]);
            chunk.next = Some((index, offset + taken));
            return Ok(chunk);
        }
        chunk.lines.push(rest);
        if bytes_left < 9 {
            chunk.next = (index + 1 < total).then_some((index + 1, 0));
            return Ok(chunk);
        }
    }
    let next_line = start.saturating_add(chunk.lines.len());
    chunk.next = (next_line < total).then_some((next_line, 0));
    Ok(chunk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_multibyte_pages_keep_their_cursor_below_the_receipt_limit() {
        let text = std::iter::repeat_n(format!("{}{}", "界".repeat(2000), "\u{1}".repeat(500)), 33).collect::<Vec<_>>().join("\n");
        let mut cursor = (0, 0);
        let mut returned = 0;
        loop {
            let chunk = read(&text, cursor.0, cursor.1).unwrap();
            let json = serde_json::json!({"lines":chunk.lines,"totalLines":chunk.total,"next":chunk.next});
            assert!(json.to_string().len() < 64 * 1024);
            returned += chunk.lines.iter().map(|line| line.chars().count()).sum::<usize>();
            let Some(next) = chunk.next else { break };
            assert_ne!(next, cursor);
            cursor = next;
        }
        assert_eq!(returned, text.chars().filter(|ch| *ch != '\n').count());
    }

    #[test]
    fn a_clipped_line_resumes_before_the_following_line() {
        let long = "界".repeat(CHAR_LIMIT + 1);
        let text = format!("first\n{long}\nlast");
        let first = read(&text, 0, 0).unwrap();
        let (line, offset) = first.next.unwrap();
        let rest = read(&text, line, offset).unwrap();
        assert_eq!(first.lines[0], "first");
        assert_eq!(format!("{}{}", first.lines[1], rest.lines[0]), long);
        assert_eq!(rest.lines[1], "last");
        assert!(rest.next.is_none());
    }
}
