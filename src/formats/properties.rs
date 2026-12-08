use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::reader::Reader;

use crate::Metadata;

/// Bytes of property XML read at most, so a padded part cannot cost more.
const MAX_BYTES: usize = 1 << 20;

/// Reads the properties of an Office or OpenDocument package, or of a flat OpenDocument file.
/// A package without readable properties has none.
pub(super) fn package(bytes: &[u8]) -> Metadata {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return read(bytes);
    };
    for name in ["docProps/core.xml", "meta.xml"] {
        let mut xml = Vec::new();
        if let Ok(part) = archive.by_name(name)
            && part.take(MAX_BYTES as u64).read_to_end(&mut xml).is_ok()
        {
            return read(&xml);
        }
    }
    Metadata::default()
}

/// Reads document properties in Dublin Core terms, which Office (`docProps/core.xml`) and
/// OpenDocument (`meta.xml`, or the `office:meta` of a flat file) share. Reading stops at the
/// document body, so a flat OpenDocument file can be passed whole.
pub(super) fn read(xml: &[u8]) -> Metadata {
    let mut reader = Reader::from_reader(xml.get(..MAX_BYTES).unwrap_or(xml));
    let mut metadata = Metadata::default();
    let mut creator = None;
    let mut keywords = Vec::new();
    loop {
        let name = match reader.read_event() {
            Ok(Event::Start(start)) => start.local_name().into_inner().to_owned(),
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        if name == "body" {
            break;
        }
        let slot = match name.as_str() {
            "title" => &mut metadata.title,
            "description" => &mut metadata.description,
            "language" => &mut metadata.language,
            "initial-creator" => &mut metadata.author,
            "creator" => &mut creator,
            "created" | "creation-date" => &mut metadata.published,
            "modified" | "date" => &mut metadata.modified,
            "keywords" | "keyword" => {
                if let Some(text) = text(&mut reader) {
                    keywords.push(text);
                }
                continue;
            }
            _ => continue,
        };
        let value = text(&mut reader);
        if slot.is_none() {
            *slot = value;
        }
    }
    metadata.author = metadata.author.or(creator);
    metadata.keywords = keywords
        .iter()
        .flat_map(|list| list.split([',', ';']))
        .map(str::trim)
        .filter(|keyword| !keyword.is_empty())
        .map(str::to_owned)
        .collect();
    metadata
}

fn text(reader: &mut Reader<&[u8]>) -> Option<String> {
    let mut text = String::new();
    loop {
        match reader.read_event().ok()? {
            Event::Text(part) => text.push_str(&part.xml10_content()),
            Event::GeneralRef(reference) => {
                let character = reference.resolve_char_ref().ok().flatten();
                let entity = quick_xml::escape::resolve_predefined_entity(&reference);
                text.extend(character.or_else(|| entity.and_then(|e| e.chars().next())));
            }
            Event::End(_) | Event::Eof => break,
            _ => {}
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn reads_office_core_properties() {
        let metadata = read(
            br#"<cp:coreProperties xmlns:cp="c" xmlns:dc="d" xmlns:dcterms="t">
            <dc:title>Data &amp; Leakage</dc:title><dc:creator>Park, J</dc:creator>
            <cp:keywords>forensics; windows, data</cp:keywords><dc:language>en-US</dc:language>
            <dcterms:created>2015-01-02T03:04:05Z</dcterms:created>
            <dcterms:modified>2018-03-05T19:23:00Z</dcterms:modified></cp:coreProperties>"#,
        );
        assert_eq!(metadata.title.as_deref(), Some("Data & Leakage"));
        assert_eq!(metadata.author.as_deref(), Some("Park, J"));
        assert_eq!(metadata.keywords, ["forensics", "windows", "data"]);
        assert_eq!(metadata.language.as_deref(), Some("en-US"));
        assert_eq!(metadata.published.as_deref(), Some("2015-01-02T03:04:05Z"));
        assert_eq!(metadata.modified.as_deref(), Some("2018-03-05T19:23:00Z"));
    }

    #[test]
    fn reads_opendocument_meta_and_stops_at_the_body() {
        let metadata = read(
            br#"<office:document><office:meta><meta:initial-creator>Ana</meta:initial-creator>
            <dc:creator>Editor</dc:creator><meta:keyword>a</meta:keyword><meta:keyword>b</meta:keyword>
            <dc:date>2024-05-01</dc:date></office:meta>
            <office:body><dc:title>not metadata</dc:title></office:body></office:document>"#,
        );
        assert_eq!(metadata.author.as_deref(), Some("Ana"));
        assert_eq!(metadata.keywords, ["a", "b"]);
        assert_eq!(metadata.modified.as_deref(), Some("2024-05-01"));
        assert_eq!(metadata.title, None);
    }
}
