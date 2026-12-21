pub(crate) const OPEN: &str = "::core::cfg_select! { craft_wingman => { ::craft_ai_agents::wingman::host!(); } _ => {";
pub(crate) const CLOSE: &str = "}} // wingman:host";
pub(crate) const EXPORTS: &str = "#![allow(macro_expanded_macro_exports_accessed_by_absolute_paths)] // wingman:macro-exports";

/// Return the unmodified bytes before and inside the bridge. Joining them recovers the
/// original Rust input for patch matching. Markers are whole lines, not Rust token strings.
pub(crate) fn unwrap_root(source: &str) -> Result<(&str, &str), String> {
    let mut cursor = 0;
    let mut opening = None;
    let mut end = None;
    for line in source.split_inclusive('\n') {
        match line.trim_end_matches(['\n', '\r']) {
            OPEN if opening.is_none() && end.is_none() => opening = Some((cursor, cursor + line.len())),
            CLOSE if opening.is_some() && end.is_none() => {
                end = Some(cursor);
                if !source[cursor + line.len()..].trim().is_empty() {
                    return Err("unexpected source after the closing host! marker".to_owned());
                }
            }
            OPEN | CLOSE => return Err("duplicate or out-of-order host! marker".to_owned()),
            _ => {}
        }
        cursor += line.len();
    }
    match (opening, end) {
        (Some((start, body)), Some(end)) => {
            let prefix = &source[..start];
            // Only macro-exporting targets need this bridge-only inner attribute. Keeping it
            // beside the marker lets the patch operate on the exact upstream preamble.
            let prefix = match prefix.split_inclusive('\n').next_back() {
                Some(line) if line.trim_end_matches(['\n', '\r']) == EXPORTS => &prefix[..prefix.len() - line.len()],
                _ => prefix,
            };
            Ok((prefix, &source[body..end]))
        }
        _ => Err(format!("expected whole-line markers `{OPEN}` and `{CLOSE}`")),
    }
}

/// A Rust include! takes items, not inner attributes or crate docs. Preserve those on the
/// actual target and verify that the selected overlay did not try to change them.
pub(crate) fn projected_body(wrapped: &str, patched: &str) -> Result<String, String> {
    let (prefix, _) = unwrap_root(wrapped)?;
    let mut offset = 0;
    let mut lines = patched.split_inclusive('\n');
    for expected in prefix.split_inclusive('\n') {
        let actual = lines.next().ok_or("projected root lost its native preamble")?;
        if expected.trim_end_matches(['\r', '\n']) != actual.trim_end_matches(['\r', '\n']) {
            return Err("overlay changed items or crate attributes before the host! marker".to_owned());
        }
        offset += actual.len();
    }
    Ok(patched[offset..].to_owned())
}
