use pdf_oxide::PdfDocument;

use crate::Metadata;

/// Reads the document information dictionary. Dates become ISO 8601 when they parse.
pub(super) fn metadata(document: &PdfDocument) -> Metadata {
    let info = document
        .trailer()
        .as_dict()
        .and_then(|trailer| trailer.get("Info"))
        .and_then(|info| document.resolve_object(info).ok());
    let field = |key: &str| {
        let value = info.as_ref()?.as_dict()?.get(key)?;
        let text = text(document.resolve_object(value).ok()?.as_string()?);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then_some(text)
    };
    Metadata {
        title: field("Title"),
        description: field("Subject"),
        author: field("Author"),
        published: field("CreationDate").map(date),
        modified: field("ModDate").map(date),
        keywords: field("Keywords")
            .map(|list| {
                list.split([',', ';'])
                    .map(str::trim)
                    .filter(|keyword| !keyword.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        ..Metadata::default()
    }
}

/// Decodes a PDF text string: UTF-16 after a byte order mark, otherwise PDFDocEncoding, read
/// as Latin-1, which it matches for every printable character but a few typographic ones.
fn text(bytes: &[u8]) -> String {
    match bytes {
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        _ => bytes.iter().copied().map(char::from).collect(),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&pair| unit(pair));
    char::decode_utf16(units)
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// `D:20150102030405Z` becomes `2015-01-02T03:04:05Z`; other text stays as written.
fn date(text: String) -> String {
    let digits = text.strip_prefix("D:").unwrap_or(&text);
    let part = |range: std::ops::Range<usize>| {
        digits
            .get(range)
            .filter(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let (Some(year), Some(month), Some(day)) = (part(0..4), part(4..6), part(6..8)) else {
        return text;
    };
    match (part(8..10), part(10..12), part(12..14)) {
        (Some(hour), Some(minute), Some(second)) => {
            let zone = match digits.get(14..) {
                Some("Z" | "Z00'00'" | "") => "Z".to_owned(),
                Some(zone) => zone.replace('\'', ":").trim_end_matches(':').to_owned(),
                None => String::new(),
            };
            format!("{year}-{month}-{day}T{hour}:{minute}:{second}{zone}")
        }
        _ => format!("{year}-{month}-{day}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{date, text};

    #[test]
    fn decodes_text_strings_and_dates() {
        assert_eq!(text(b"\xfe\xff\x00A\x00\xe9"), "Aé");
        assert_eq!(text(b"Caf\xe9"), "Café");
        assert_eq!(date("D:20150102030405Z".into()), "2015-01-02T03:04:05Z");
        assert_eq!(
            date("D:20150102030405-05'00'".into()),
            "2015-01-02T03:04:05-05:00"
        );
        assert_eq!(date("D:20150102".into()), "2015-01-02");
        assert_eq!(date("yesterday".into()), "yesterday");
    }
}
