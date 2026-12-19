use quick_xml::events::Event;
use quick_xml::reader::Reader;

use super::text;
use crate::model::Block;

/// Elements open at once before deeper ones are read as part of their parent.
const MAX_DEPTH: usize = 256;

/// Bytes parsed to tell XML from HTML or Markdown that opens with a tag.
const SAMPLE_BYTES: usize = 64 << 10;

/// Whether the text is well-formed XML: a root element, and the first 64 KiB parse with every
/// end tag matching its start tag.
pub(super) fn detect(bytes: &[u8]) -> bool {
    let sample = bytes.get(..SAMPLE_BYTES).unwrap_or(bytes);
    let sample = &sample[..sample
        .iter()
        .rposition(|&byte| byte == b'>')
        .map_or(0, |end| end + 1)];
    let text = text::lines(sample);
    if !text.trim_start().starts_with('<') {
        return false;
    }
    let mut reader = Reader::from_str(&text);
    let mut root = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(_) | Event::Empty(_)) => root = true,
            Ok(Event::Eof) => return root,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

/// The document's text in order, each piece labelled with its element's name. Pieces of the
/// same parent form one paragraph, one per line.
pub(super) fn blocks(bytes: &[u8]) -> Vec<Block> {
    let text = text::lines(bytes);
    let mut reader = Reader::from_str(&text);
    let mut stack: Vec<String> = Vec::new();
    let mut blocks = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut parent = usize::MAX;
    let mut pending = String::new();
    loop {
        let piece = match reader.read_event() {
            Ok(Event::Start(start)) => {
                if stack.len() < MAX_DEPTH {
                    stack.push(start.local_name().into_inner().to_owned());
                }
                continue;
            }
            Ok(Event::End(_)) => {
                if !pending.trim().is_empty() {
                    let name = stack.last().cloned().unwrap_or_default();
                    let depth = stack.len().saturating_sub(1);
                    if depth != parent {
                        blocks.extend(text::paragraph(lines.iter().map(String::as_str)));
                        lines.clear();
                        parent = depth;
                    }
                    let value = pending.split_whitespace().collect::<Vec<_>>().join(" ");
                    lines.push(format!("{name}: {value}"));
                }
                pending.clear();
                stack.pop();
                continue;
            }
            Ok(Event::Text(text)) => text.xml10_content().into_owned(),
            Ok(Event::CData(text)) => text.xml10_content().into_owned(),
            Ok(Event::GeneralRef(reference)) => reference
                .resolve_char_ref()
                .ok()
                .flatten()
                .map(String::from)
                .or_else(|| {
                    quick_xml::escape::resolve_predefined_entity(&reference).map(str::to_owned)
                })
                .unwrap_or_default(),
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        pending.push_str(&piece);
    }
    blocks.extend(text::paragraph(lines.iter().map(String::as_str)));
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    #[test]
    fn labels_text_with_element_names() {
        let xml = br#"<?xml version="1.0"?><!-- c --><catalog><book id="1"><title>Rain &amp; *sun*</title><year>2024</year></book><book><title>Snow</title></book></catalog>"#;
        assert!(detect(xml));
        assert_eq!(
            render::markdown(&blocks(xml)).unwrap(),
            "title: Rain & \\*sun\\*\nyear: 2024\ntitle: Snow"
        );
        assert!(!detect(b"plain words"));
        assert!(!detect(b"<div align=\"center\">\n<picture><source srcset=\"a.svg\"></picture></div>\n\n# Rust\n"));
    }
}
