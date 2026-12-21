pub(super) fn unlabelled_sse(bytes: &[u8], scanned: &mut usize) -> Option<bool> {
    if *scanned == 0 {
        if bytes.len() < 3 && b"\xef\xbb\xbf".starts_with(bytes) {
            return None;
        }
        if bytes.starts_with(b"\xef\xbb\xbf") {
            *scanned = 3;
        }
    }
    *scanned += bytes[*scanned..].iter().take_while(|byte| byte.is_ascii_whitespace()).count();
    let bytes = &bytes[*scanned..];
    if bytes.is_empty() {
        return None;
    }
    for field in [b":".as_slice(), b"data", b"event", b"id", b"retry"] {
        if bytes.starts_with(field) {
            return bytes.get(field.len()).map(|next| field == b":" || matches!(next, b':' | b'\r' | b'\n'));
        }
        if field.starts_with(bytes) {
            return None;
        }
    }
    Some(false)
}
