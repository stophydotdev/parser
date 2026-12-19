use super::text;
use crate::model::Block;

const SAMPLE_BYTES: usize = 64 << 10;

/// Whether the bytes read as text: no NUL bytes, and control characters other than tabs, line
/// breaks and form feeds in under one byte in a hundred.
pub(super) fn is_text(bytes: &[u8]) -> bool {
    let bytes = text::without_bom(bytes);
    let sample = bytes.get(..SAMPLE_BYTES).unwrap_or(&bytes);
    let controls = sample
        .iter()
        .filter(|&&byte| byte < b' ' && !matches!(byte, b'\t' | b'\n' | b'\r' | 0x0c))
        .count();
    !sample.trim_ascii().is_empty() && !sample.contains(&0) && controls * 100 < sample.len()
}

/// Whether text is written in Markdown: it has an ATX heading, a code fence or a link.
pub(super) fn is_markdown(bytes: &[u8]) -> bool {
    let text = text::lines(bytes);
    text.contains("](")
        || text.lines().any(|line| {
            let line = line.trim_start();
            let hashes = line.len() - line.trim_start_matches('#').len();
            line.starts_with("```")
                || ((1..=6).contains(&hashes) && line[hashes..].starts_with(' '))
        })
}

/// Markdown as the document wrote it.
pub(super) fn markdown(bytes: &[u8]) -> String {
    text::lines(bytes).trim().to_owned()
}

/// Plain text as paragraphs split at blank lines, keeping each line.
pub(super) fn blocks(bytes: &[u8]) -> Vec<Block> {
    text::lines(bytes)
        .split("\n\n")
        .filter_map(|paragraph| text::paragraph(paragraph.lines()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    #[test]
    fn tells_text_from_binary_and_markdown_from_plain() {
        assert!(is_text(b"User-agent: *\nDisallow: /private\n"));
        assert!(!is_text(b"\x89PNG\r\n\x1a\n\0\0\0"));
        assert!(!is_text(b"  \n"));
        assert!(is_markdown(b"Intro\n\n## Usage\n"));
        assert!(is_markdown(b"See [docs](https://a.example)."));
        assert!(!is_markdown(b"#hashtag and plain words\n"));
    }

    #[test]
    fn plain_text_keeps_lines_and_escapes_markdown() {
        let markdown = render::markdown(&blocks(
            b"User-agent: *\r\nDisallow: /a_b\r\n\r\n\r\n# not a heading\n",
        ))
        .unwrap();
        assert_eq!(
            markdown,
            "User-agent: *\nDisallow: /a_b\n\n\\# not a heading"
        );
    }
}
