use std::borrow::Cow;
use std::cell::{Cell, OnceCell};
use std::collections::HashMap;
use std::io::{self, BufReader, Cursor, Read};

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use zip::ZipArchive;
use zip::read::ZipFile;

use crate::ExtractError;

/// Decompressed XML a workbook may contain, across all parts.
const MAX_XML_BYTES: u64 = 512 << 20;

const WORKBOOK_TYPES: [&str; 4] = [
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
    "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
    "application/vnd.ms-excel.template.macroEnabled.main+xml",
];

/// An Open Packaging Conventions ZIP package that reads parts as streamed XML.
pub(super) struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    remaining: Cell<u64>,
    /// Part names are case-insensitive; most packages match exactly, so this builds on demand.
    folded_names: OnceCell<HashMap<Vec<u8>, usize>>,
}

pub(super) type Xml<'p, 'a> = Reader<BufReader<Limited<'p, ZipFile<'p, Cursor<&'a [u8]>>>>>;

pub(super) struct Relationship {
    pub id: String,
    pub kind: String,
    pub target: String,
}

impl<'a> Package<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        if !bytes.starts_with(b"PK\x03\x04") {
            return None;
        }
        Some(Self {
            archive: ZipArchive::new(Cursor::new(bytes)).ok()?,
            remaining: Cell::new(MAX_XML_BYTES),
            folded_names: OnceCell::new(),
        })
    }

    /// Streams a part's XML, or returns `None` when the package has no such part.
    pub(super) fn xml(&mut self, path: &str) -> Result<Option<Xml<'_, 'a>>, ExtractError> {
        let index = self.archive.index_for_name(path).or_else(|| {
            self.folded_names
                .get_or_init(|| {
                    let names = self.archive.file_names_raw().enumerate();
                    names
                        .map(|(index, name)| (name.to_ascii_lowercase(), index))
                        .collect()
                })
                .get(path.to_ascii_lowercase().as_bytes())
                .copied()
        });
        let Some(index) = index else {
            return Ok(None);
        };
        let file = self
            .archive
            .by_index(index)
            .map_err(|_| ExtractError::InvalidWorkbook)?;
        let limited = Limited {
            inner: file,
            remaining: &self.remaining,
        };
        Ok(Some(Reader::from_reader(BufReader::with_capacity(
            1 << 16,
            limited,
        ))))
    }

    /// The path of the workbook part that `[Content_Types].xml` declares.
    pub(super) fn workbook(&mut self) -> Result<Option<String>, ExtractError> {
        let Some(mut xml) = self.xml("[Content_Types].xml")? else {
            return Ok(None);
        };
        let mut workbook = None;
        walk(&mut xml, |tag| {
            if let Tag::Open(element) = tag
                && element.local_name().as_ref() == "Override"
                && attribute(element, "ContentType")
                    .is_some_and(|kind| WORKBOOK_TYPES.contains(&kind.as_ref()))
            {
                workbook = attribute(element, "PartName")
                    .map(|name| name.trim_start_matches('/').to_owned());
            }
        })?;
        Ok(workbook)
    }

    /// The relationships of a part, with targets resolved to package paths.
    pub(super) fn relationships(&mut self, part: &str) -> Result<Vec<Relationship>, ExtractError> {
        let (directory, name) = part.rsplit_once('/').unwrap_or(("", part));
        let path = if directory.is_empty() {
            format!("_rels/{name}.rels")
        } else {
            format!("{directory}/_rels/{name}.rels")
        };
        let Some(mut xml) = self.xml(&path)? else {
            return Ok(Vec::new());
        };
        let mut relationships = Vec::new();
        walk(&mut xml, |tag| {
            if let Tag::Open(element) = tag
                && element.local_name().as_ref() == "Relationship"
                && attribute(element, "TargetMode").is_none_or(|mode| mode != "External")
                && let (Some(id), Some(kind), Some(target)) = (
                    attribute(element, "Id"),
                    attribute(element, "Type"),
                    attribute(element, "Target"),
                )
            {
                relationships.push(Relationship {
                    id: id.into_owned(),
                    kind: kind.into_owned(),
                    target: resolve(directory, &target),
                });
            }
        })?;
        Ok(relationships)
    }
}

/// Resolves a relationship target against the source part's directory.
fn resolve(directory: &str, target: &str) -> String {
    let mut segments: Vec<&str> = match target.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => directory
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect(),
    };
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            segment => segments.push(segment),
        }
    }
    segments.join("/")
}

/// Counts decompressed bytes against the package budget so a ZIP bomb fails fast.
pub(super) struct Limited<'p, R> {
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

pub(super) fn xml_error(error: &quick_xml::Error) -> ExtractError {
    match error {
        quick_xml::Error::Io(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            ExtractError::TooLarge
        }
        _ => ExtractError::InvalidWorkbook,
    }
}

pub(super) enum Tag<'e> {
    Open(&'e BytesStart<'e>),
    Close(&'e str),
}

/// Visits every element of a part that holds no text we need.
pub(super) fn walk(
    xml: &mut Xml<'_, '_>,
    mut visit: impl FnMut(Tag<'_>),
) -> Result<(), ExtractError> {
    let mut buffer = Vec::new();
    loop {
        match xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?
        {
            Event::Start(element) => visit(Tag::Open(&element)),
            Event::Empty(element) => {
                visit(Tag::Open(&element));
                visit(Tag::Close(element.local_name().as_ref()));
            }
            Event::End(element) => visit(Tag::Close(element.local_name().as_ref())),
            Event::Eof => return Ok(()),
            _ => {}
        }
        buffer.clear();
    }
}

/// An attribute's unescaped value, matched by local name so any namespace prefix works.
pub(super) fn attribute<'e>(element: &'e BytesStart<'_>, name: &str) -> Option<Cow<'e, str>> {
    element
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
}

/// Parses an OOXML boolean attribute value.
pub(super) fn truthy(value: &str) -> bool {
    matches!(value, "1" | "true")
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn resolves_relationship_targets() {
        assert_eq!(
            resolve("xl", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(resolve("xl", "/xl/styles.xml"), "xl/styles.xml");
        assert_eq!(
            resolve("xl/worksheets", "../sharedStrings.xml"),
            "xl/sharedStrings.xml"
        );
    }
}
