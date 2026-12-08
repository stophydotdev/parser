use std::borrow::Cow;

use crate::model::Block;
use crate::render::{Emphasis, Inline};

const WINDOWS_1252_C1: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Decodes Windows-1252, which agrees with Latin-1 except for the C1 range.
pub(super) fn windows_1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&byte| match byte {
            0x80..=0x9f => WINDOWS_1252_C1[usize::from(byte - 0x80)],
            _ => char::from(byte),
        })
        .collect()
}

/// Reads text as UTF-8, or as Windows-1252 when the bytes are not valid UTF-8.
pub(super) fn decode(bytes: &[u8]) -> Cow<'_, str> {
    match str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(windows_1252(bytes)),
    }
}

/// Removes a byte order mark. UTF-16 text becomes UTF-8, because every reader here
/// scans for ASCII delimiters.
pub(super) fn without_bom(bytes: &[u8]) -> Cow<'_, [u8]> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return Cow::Owned(utf16(rest, u16::from_le_bytes).into_bytes());
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return Cow::Owned(utf16(rest, u16::from_be_bytes).into_bytes());
    }
    Cow::Borrowed(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&pair| unit(pair));
    char::decode_utf16(units)
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// One paragraph of escaped plain text that keeps the given line breaks, or `None` when the
/// lines hold no text.
pub(super) fn paragraph<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<Block> {
    let mut inline = Inline::default();
    for line in lines
        .into_iter()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        inline.line_break();
        inline.text(line, Emphasis::default());
    }
    let markdown = inline.finish();
    (!markdown.is_empty()).then_some(Block::Paragraph(markdown))
}

/// Decoded text with Windows and old Mac line endings made `\n`.
pub(super) fn lines(bytes: &[u8]) -> String {
    decode(&without_bom(bytes))
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::{decode, windows_1252, without_bom};

    #[test]
    fn windows_1252_maps_the_c1_range_and_latin_1() {
        assert_eq!(windows_1252(b"caf\xe9 \x93hi\x94 \x80 5"), "café “hi” € 5");
    }

    #[test]
    fn decode_prefers_utf8() {
        assert_eq!(decode("café".as_bytes()), "café");
        assert_eq!(decode(b"caf\xe9"), "café");
    }

    #[test]
    fn without_bom_converts_utf16() {
        let little: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain("a,é".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let big: Vec<u8> = [0xfe, 0xff]
            .into_iter()
            .chain("a,é".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(&*without_bom(&little), "a,é".as_bytes());
        assert_eq!(&*without_bom(&big), "a,é".as_bytes());
        assert_eq!(&*without_bom(b"\xef\xbb\xbfa,b"), b"a,b");
    }
}
