use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicU64, Ordering};

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::styles::Styles;
use super::xml::{self, Body, Xml, attribute};
use crate::formats::Format;
use crate::formats::ooxml::{Limited, MAX_RESERVED};
use crate::{ParseError, Stop};

/// Decompressed XML a package may contain, across all parts.
const MAX_XML_BYTES: u64 = 512 << 20;
const MAX_MANIFEST_BYTES: u64 = 1 << 20;

/// An OpenDocument file: a ZIP package, or a single flat XML document.
pub(super) enum OdfFile<'a> {
    Package {
        archive: ZipArchive<Cursor<&'a [u8]>>,
        remaining: AtomicU64,
    },
    Flat(&'a [u8]),
}

/// The format named by an OpenDocument media type, for text, spreadsheet and presentation
/// documents and their templates.
fn format(media_type: &str) -> Option<Format> {
    let kind = media_type
        .trim()
        .strip_prefix("application/vnd.oasis.opendocument.")?;
    match kind.strip_suffix("-template").unwrap_or(kind) {
        "text" | "text-master" | "text-web" => Some(Format::Odt),
        "spreadsheet" => Some(Format::Ods),
        "presentation" => Some(Format::Odp),
        _ => None,
    }
}

/// Identifies an OpenDocument file from its bytes: the `mimetype` entry that the format puts
/// first and uncompressed in the ZIP, falling back to the named entry and then the manifest
/// for packages written out of order, or the root element of a flat XML document.
pub(in crate::formats) fn detect(bytes: &[u8]) -> Option<Format> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return flat_format(bytes);
    }
    if let Some(media_type) = leading_mimetype(bytes) {
        return format(media_type);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
    if let Some(media_type) = small_entry(&mut archive, "mimetype")
        && let Some(format) = std::str::from_utf8(&media_type).ok().and_then(format)
    {
        return Some(format);
    }
    let manifest = small_entry(&mut archive, "META-INF/manifest.xml")?;
    let mut reader = Reader::from_reader(manifest.as_slice());
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer).ok()? {
            Event::Start(element) | Event::Empty(element)
                if element.name().as_ref() == "manifest:file-entry"
                    && attribute(&element, "manifest:full-path").as_deref() == Some("/") =>
            {
                return attribute(&element, "manifest:media-type").and_then(|kind| format(&kind));
            }
            Event::Eof => return None,
            _ => {}
        }
        buffer.clear();
    }
}

/// The content of a stored, nonempty `mimetype` entry at the start of the ZIP.
pub(in crate::formats) fn leading_mimetype(bytes: &[u8]) -> Option<&str> {
    let header = bytes.get(..30)?;
    let u16_at =
        |offset: usize| usize::from(u16::from_le_bytes([header[offset], header[offset + 1]]));
    let size = u32::from_le_bytes([header[18], header[19], header[20], header[21]]);
    let (name_length, extra_length) = (u16_at(26), u16_at(28));
    if u16_at(8) != 0 || size == 0 || bytes.get(30..30 + name_length)? != b"mimetype" {
        return None;
    }
    let start = 30 + name_length + extra_length;
    let content = bytes.get(start..start + usize::try_from(size).ok()?)?;
    std::str::from_utf8(content).ok()
}

fn small_entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let file = archive.by_name(name).ok()?;
    let mut content = Vec::new();
    file.take(MAX_MANIFEST_BYTES)
        .read_to_end(&mut content)
        .ok()?;
    Some(content)
}

/// The format a flat XML document declares on its `office:document` root.
fn flat_format(bytes: &[u8]) -> Option<Format> {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if !text.trim_ascii_start().starts_with(b"<") {
        return None;
    }
    let mut reader = Reader::from_reader(text);
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer).ok()? {
            Event::Start(element) => {
                return (element.name().as_ref() == "office:document")
                    .then(|| attribute(&element, "office:mimetype"))
                    .flatten()
                    .and_then(|kind| format(&kind));
            }
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) | Event::DocType(_) => {}
            Event::Text(text) if text.trim().is_empty() => {}
            _ => return None,
        }
        buffer.clear();
    }
}

impl<'a> OdfFile<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        if bytes.starts_with(b"PK\x03\x04") {
            return Some(Self::Package {
                archive: ZipArchive::new(Cursor::new(bytes)).ok()?,
                remaining: AtomicU64::new(MAX_XML_BYTES),
            });
        }
        flat_format(bytes)?;
        Some(Self::Flat(bytes))
    }

    /// Reads the document's styles and then its content through `styles` and `body`.
    pub(super) fn read(
        &mut self,
        styles: &mut Styles,
        body: &mut impl Body,
        stop: Option<&Stop>,
    ) -> Result<(), ParseError> {
        match self {
            Self::Flat(bytes) => {
                let mut xml: Xml<'_> = Reader::from_reader(*bytes);
                xml::read(&mut xml, styles, body, stop)
            }
            Self::Package { .. } => {
                styles.master_part = true;
                self.part("styles.xml", styles, body, stop)?;
                styles.master_part = false;
                if self.part("content.xml", styles, body, stop)? {
                    Ok(())
                } else {
                    Err(ParseError::InvalidOpenDocument)
                }
            }
        }
    }

    /// Reads one part of a package into memory and parses it through `styles` and `body`,
    /// returning whether the package has it. A part whose declared size exceeds what is left of
    /// the package's decompression budget is refused before it is read, and what it inflates to
    /// counts against that budget.
    pub(super) fn part(
        &mut self,
        name: &str,
        styles: &mut Styles,
        body: &mut impl Body,
        stop: Option<&Stop>,
    ) -> Result<bool, ParseError> {
        let Self::Package { archive, remaining } = self else {
            return Ok(false);
        };
        let Some(index) = archive.index_for_name(name) else {
            return Ok(false);
        };
        let file = archive
            .by_index(index)
            .map_err(|_| ParseError::InvalidOpenDocument)?;
        if file.size() > remaining.load(Ordering::Relaxed) {
            return Err(ParseError::TooLarge);
        }
        let reserved =
            usize::try_from(file.size()).map_or(MAX_RESERVED, |size| size.min(MAX_RESERVED));
        let mut bytes = Vec::with_capacity(reserved);
        Limited {
            inner: file,
            remaining,
        }
        .read_to_end(&mut bytes)
        .map_err(|error| xml::io_invalid(&error))?;
        xml::read(
            &mut Reader::from_reader(bytes.as_slice()),
            styles,
            body,
            stop,
        )?;
        Ok(true)
    }

    /// The embedded objects of a package, by directory, such as `Object 1`.
    pub(super) fn objects(&self) -> Vec<String> {
        let Self::Package { archive, .. } = self else {
            return Vec::new();
        };
        archive
            .file_names()
            .flatten()
            .filter_map(|name| Some(name.strip_suffix("/content.xml")?.to_owned()))
            .filter(|directory| !directory.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_media_types_to_formats() {
        assert_eq!(
            format("application/vnd.oasis.opendocument.text"),
            Some(Format::Odt)
        );
        assert_eq!(
            format("application/vnd.oasis.opendocument.spreadsheet-template\n"),
            Some(Format::Ods)
        );
        assert_eq!(
            format("application/vnd.oasis.opendocument.presentation"),
            Some(Format::Odp)
        );
        assert_eq!(format("application/vnd.oasis.opendocument.graphics"), None);
    }

    #[test]
    fn stops_reading_past_the_decompressed_budget() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, &[b' '; 600]).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let mut document = OdfFile::open(&bytes).unwrap();
        if let OdfFile::Package { remaining, .. } = &document {
            remaining.store(100, std::sync::atomic::Ordering::Relaxed);
        }
        let mut flow = super::super::flow::Flow::new(false);
        let read = document.part("content.xml", &mut Styles::default(), &mut flow, None);
        assert_eq!(read, Err(ParseError::TooLarge));
    }

    #[test]
    fn refuses_a_part_whose_declared_size_exceeds_the_budget() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, b"<a/>").unwrap();
        let mut bytes = zip.finish().unwrap().into_inner();
        let entry = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[entry + 24..entry + 28].copy_from_slice(&(u32::MAX - 1).to_le_bytes());
        let mut document = OdfFile::open(&bytes).unwrap();
        let mut flow = super::super::flow::Flow::new(false);
        let read = document.part("content.xml", &mut Styles::default(), &mut flow, None);
        assert_eq!(read, Err(ParseError::TooLarge));
    }
}
