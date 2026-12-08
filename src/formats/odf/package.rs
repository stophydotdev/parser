use std::cell::Cell;
use std::io::{self, BufRead, BufReader, Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::styles::Styles;
use super::xml::{self, Body, Xml, attribute};
use crate::Error;
use crate::formats::{Format, title};

/// Decompressed XML a package may contain, across all parts.
const MAX_XML_BYTES: u64 = 512 << 20;
const MAX_MANIFEST_BYTES: u64 = 1 << 20;

/// An OpenDocument file: a ZIP package, or a single flat XML document.
pub(super) enum Document<'a> {
    Package {
        archive: ZipArchive<Cursor<&'a [u8]>>,
        remaining: Cell<u64>,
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
fn leading_mimetype(bytes: &[u8]) -> Option<&str> {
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

impl<'a> Document<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        if bytes.starts_with(b"PK\x03\x04") {
            return Some(Self::Package {
                archive: ZipArchive::new(Cursor::new(bytes)).ok()?,
                remaining: Cell::new(MAX_XML_BYTES),
            });
        }
        flat_format(bytes)?;
        Some(Self::Flat(bytes))
    }

    /// Streams the document's styles and then its content through `styles` and `body`.
    pub(super) fn read(&mut self, styles: &mut Styles, body: &mut impl Body) -> Result<(), Error> {
        match self {
            Self::Flat(bytes) => {
                let mut xml: Xml<'_> = Reader::from_reader(Box::new(*bytes));
                xml::read(&mut xml, styles, body)
            }
            Self::Package { .. } => {
                styles.master_part = true;
                self.part("styles.xml", styles, body)?;
                styles.master_part = false;
                if self.part("content.xml", styles, body)? {
                    Ok(())
                } else {
                    Err(Error::InvalidOpenDocument)
                }
            }
        }
    }

    /// Streams one part of a package and returns whether the package has it.
    pub(super) fn part(
        &mut self,
        name: &str,
        styles: &mut Styles,
        body: &mut impl Body,
    ) -> Result<bool, Error> {
        let Self::Package { archive, remaining } = self else {
            return Ok(false);
        };
        let Some(index) = archive.index_for_name(name) else {
            return Ok(false);
        };
        let file = archive
            .by_index(index)
            .map_err(|_| Error::InvalidOpenDocument)?;
        let limited = Limited {
            inner: file,
            remaining,
        };
        let source: Box<dyn BufRead + '_> = Box::new(BufReader::with_capacity(1 << 16, limited));
        xml::read(&mut Reader::from_reader(source), styles, body)?;
        Ok(true)
    }

    /// The title in the document's metadata: `meta.xml` in a package, or the `office:meta`
    /// that opens a flat document.
    pub(super) fn title(&mut self) -> Option<String> {
        match self {
            Self::Package { archive, .. } => title::dublin_core(&small_entry(archive, "meta.xml")?),
            Self::Flat(bytes) => {
                title::dublin_core(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
            }
        }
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

/// Counts decompressed bytes against the package budget so a ZIP bomb fails fast.
struct Limited<'p, R> {
    inner: R,
    remaining: &'p Cell<u64>,
}

impl<R: Read> Read for Limited<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        let remaining = self
            .remaining
            .get()
            .checked_sub(read as u64)
            .ok_or(io::ErrorKind::FileTooLarge)?;
        self.remaining.set(remaining);
        Ok(read)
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
        let remaining = Cell::new(10);
        let mut limited = Limited {
            inner: &[0u8; 16][..],
            remaining: &remaining,
        };
        let mut buffer = [0u8; 8];
        assert_eq!(limited.read(&mut buffer).unwrap(), 8);
        let error = limited.read(&mut buffer).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }
}
