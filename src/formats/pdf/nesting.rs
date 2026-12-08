/// How deep arrays and dictionaries may nest. pdf_oxide parses nesting recursively with no
/// limit, so a document nested a few thousand levels deep overflows the stack and aborts the
/// process. Real documents stay far below this.
const MAX_DEPTH: usize = 256;

/// Whether PDF syntax in `bytes`, a whole file or a decoded content stream, nests arrays or
/// dictionaries deeper than [`MAX_DEPTH`]. Skips strings, comments and stream data, whose
/// brackets are not syntax.
pub(super) fn too_deep(bytes: &[u8]) -> bool {
    let mut depth = 0_usize;
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let next = bytes.get(index + 1).copied();
        index += 1;
        match (byte, next) {
            (b'[', _) => depth += 1,
            (b'<', Some(b'<')) => {
                depth += 1;
                index += 1;
            }
            (b']', _) => depth = depth.saturating_sub(1),
            (b'>', Some(b'>')) => {
                depth = depth.saturating_sub(1);
                index += 1;
            }
            (b'<', _) => index = after(bytes, index, |byte| byte == b'>'),
            (b'%', _) => index = after(bytes, index, |byte| matches!(byte, b'\r' | b'\n')),
            (b'(', _) => index = after_string(bytes, index),
            (b's', Some(b't')) if bytes[index - 1..].starts_with(b"stream") => {
                let data = &bytes[index + 5..];
                if matches!(data.first(), Some(b'\r' | b'\n')) {
                    index += 5 + memchr::memmem::find(data, b"endstream").unwrap_or(data.len());
                }
            }
            _ => {}
        }
        if depth > MAX_DEPTH {
            return true;
        }
    }
    false
}

/// The index after the first byte from `start` that `end` accepts.
fn after(bytes: &[u8], start: usize, end: impl Fn(u8) -> bool) -> usize {
    bytes[start..]
        .iter()
        .position(|&byte| end(byte))
        .map_or(bytes.len(), |offset| start + offset + 1)
}

/// The index after a literal string whose opening parenthesis ends at `start`. Strings
/// nest balanced parentheses and escape others with a backslash.
fn after_string(bytes: &[u8], mut index: usize) -> usize {
    let mut depth = 1_usize;
    while let Some(&byte) = bytes.get(index) {
        index += 1;
        match byte {
            b'\\' => index += 1,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::{MAX_DEPTH, too_deep};

    fn nested(open: &str, close: &str, depth: usize) -> Vec<u8> {
        format!("<< /A {}1{} >>", open.repeat(depth), close.repeat(depth)).into_bytes()
    }

    #[test]
    fn counts_arrays_and_dictionaries() {
        assert!(!too_deep(&nested("[", "]", MAX_DEPTH - 1)));
        assert!(too_deep(&nested("[", "]", MAX_DEPTH)));
        assert!(too_deep(&nested("<< /B ", ">>", MAX_DEPTH)));
        assert!(too_deep(&nested("[<< /B ", ">>]", MAX_DEPTH / 2)));
    }

    #[test]
    fn ignores_brackets_in_strings_comments_and_streams() {
        let brackets = "[<<".repeat(MAX_DEPTH);
        for text in [
            format!("({brackets} \\) ( ) )"),
            format!("<5B5B> % {brackets}\n"),
            format!("<< /Length 1 >>\nstream\n{brackets}\nendstream"),
        ] {
            assert!(!too_deep(text.as_bytes()), "{text}");
        }
        assert!(too_deep(format!("/Substream {brackets}").as_bytes()));
    }
}
