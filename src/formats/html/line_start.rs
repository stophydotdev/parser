/// Escapes each line that would otherwise start a Markdown heading, quote, list item or
/// setext underline, copying the text only when some line needs it.
pub(super) fn escape(text: &mut String) {
    let mut escaped: Option<String> = None;
    let mut copied = 0;
    let mut start = 0;
    for line in text.split('\n') {
        if let Some(offset) = escape_offset(line) {
            let at = start + offset;
            let out = escaped.get_or_insert_with(|| String::with_capacity(text.len() + 8));
            out.push_str(&text[copied..at]);
            out.push('\\');
            copied = at;
        }
        start += line.len() + 1;
    }
    if let Some(mut out) = escaped {
        out.push_str(&text[copied..]);
        *text = out;
    }
}

fn escape_offset(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let ordered = digits > 0
        && digits <= 9
        && matches!(bytes.get(digits), Some(b'.' | b')'))
        && bytes.get(digits + 1).is_none_or(|&byte| byte == b' ');
    if ordered {
        return Some(digits);
    }
    let marker = match bytes.first() {
        Some(b'#' | b'>') => true,
        Some(b'-' | b'+' | b'=') => bytes
            .get(1)
            .is_none_or(|&byte| byte == b' ' || byte == bytes[0]),
        _ => false,
    };
    marker.then_some(0)
}

#[cfg(test)]
mod tests {
    use super::escape;

    fn escaped(text: &str) -> String {
        let mut text = text.to_owned();
        escape(&mut text);
        text
    }

    #[test]
    fn punctuation_inside_lines_stays_unchanged() {
        let text = "Prices rose 3.5% (see note 2). A well-known co-op + partners = growth > 0 #1\nNext line, e-mail.";
        assert_eq!(escaped(text), text);
    }

    #[test]
    fn line_starts_that_read_as_markdown_are_escaped() {
        assert_eq!(
            escaped(
                "# not a heading\nplain\n- not an item\n12. not a list\n3) nor this\n> quote\n==\n-x\n1.5 stays"
            ),
            "\\# not a heading\nplain\n\\- not an item\n12\\. not a list\n3\\) nor this\n\\> quote\n\\==\n-x\n1.5 stays"
        );
    }
}
