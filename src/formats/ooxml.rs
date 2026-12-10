use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, BufReader, Cursor, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use zip::ZipArchive;
use zip::read::ZipFile;

use crate::ParseError;
use crate::model::ListItem;
use crate::render::{Emphasis, Inline};

/// The most XML a package may inflate, across all parts.
pub(super) const MAX_INFLATED: u64 = 512 << 20;
/// The most one part read as text may inflate.
pub(super) const MAX_PART: u64 = 256 << 20;
/// The most memory reserved up front for a part, whatever size its header claims.
pub(super) const MAX_RESERVED: usize = 16 << 20;

/// The Office format a package is read as.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Docx,
    Pptx,
    Xlsx,
}

impl Kind {
    fn invalid(self) -> ParseError {
        match self {
            Self::Docx => ParseError::InvalidDocx,
            Self::Pptx => ParseError::InvalidPresentation,
            Self::Xlsx => ParseError::InvalidWorkbook,
        }
    }

    fn main_types(self) -> &'static [&'static str] {
        match self {
            Self::Docx => &[
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
                "application/vnd.ms-word.document.macroEnabled.main+xml",
                "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
            ],
            Self::Pptx => &[
                "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
                "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
                "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
                "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
                "application/vnd.ms-powerpoint.slideshow.macroEnabled.main+xml",
                "application/vnd.ms-powerpoint.template.macroEnabled.main+xml",
            ],
            Self::Xlsx => &[
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
                "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
                "application/vnd.ms-excel.template.macroEnabled.main+xml",
            ],
        }
    }
}

/// An Open Packaging Conventions ZIP. Parts are read against one decompression budget,
/// which clones share.
#[derive(Clone)]
pub(super) struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    kind: Kind,
    remaining: Arc<AtomicU64>,
    /// The largest size a part opened against `remaining` declared.
    largest: Arc<AtomicU64>,
    /// Part names are case-insensitive; most packages match exactly, so this builds on demand.
    folded_names: OnceLock<HashMap<Vec<u8>, usize>>,
}

type Part<'p, 'a> = Limited<'p, ZipFile<'p, Cursor<&'a [u8]>>>;

/// A part's XML, streamed and counted against the package budget.
pub(super) type Xml<'p, 'a> = Reader<BufReader<Part<'p, 'a>>>;

pub(super) struct Relationship {
    pub id: String,
    /// The last segment of the relationship type, such as `styles`.
    pub kind: String,
    /// The package path of an internal relationship, or the URL of an external one.
    pub target: String,
    pub external: bool,
}

#[derive(Default)]
pub(super) struct Relationships(Vec<Relationship>);

impl Relationships {
    /// The package path of the first internal relationship of `kind`.
    pub(super) fn part(&self, kind: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|relationship| !relationship.external && relationship.kind == kind)
            .map(|relationship| relationship.target.as_str())
    }

    /// The internal relationships of `kind`, in file order.
    pub(super) fn parts<'r>(&'r self, kind: &'r str) -> impl Iterator<Item = &'r Relationship> {
        self.0
            .iter()
            .filter(move |relationship| !relationship.external && relationship.kind == kind)
    }

    /// The package path of the internal relationship `id`.
    pub(super) fn target(&self, id: &str) -> Option<&str> {
        self.find(id, false)
    }

    /// The URL of the external relationship `id`, such as a hyperlink.
    pub(super) fn external(&self, id: &str) -> Option<&str> {
        self.find(id, true)
    }

    fn find(&self, id: &str, external: bool) -> Option<&str> {
        self.0
            .iter()
            .find(|relationship| relationship.id == id && relationship.external == external)
            .map(|relationship| relationship.target.as_str())
    }
}

/// Whether `bytes` is a package whose content types declare a main part of `kind`.
pub(super) fn detect(bytes: &[u8], kind: Kind) -> bool {
    Package::open(bytes, kind)
        .and_then(|mut package| package.main_part())
        .is_ok_and(|main| main.is_some())
}

impl<'a> Package<'a> {
    pub(super) fn open(bytes: &'a [u8], kind: Kind) -> Result<Self, ParseError> {
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err(kind.invalid());
        }
        Ok(Self {
            archive: ZipArchive::new(Cursor::new(bytes)).map_err(|_| kind.invalid())?,
            kind,
            remaining: Arc::new(AtomicU64::new(MAX_INFLATED)),
            largest: Arc::new(AtomicU64::new(0)),
            folded_names: OnceLock::new(),
        })
    }

    /// A copy whose reads, and its clones', draw on a budget of their own that starts where this
    /// one stands, for reads that may be thrown away and done again here.
    pub(super) fn fork(&self) -> Self {
        Self {
            remaining: Arc::new(AtomicU64::new(self.remaining.load(Ordering::Relaxed))),
            largest: Arc::new(AtomicU64::new(0)),
            ..self.clone()
        }
    }

    /// Whether the reads this package and its clones made, which all fit its budget in the order
    /// they ran, surely fit in any other. Opening a part checks the size it declares against what
    /// earlier reads left, so this holds when no part declared more than all the reads left.
    pub(super) fn fits_in_any_order(&self) -> bool {
        self.largest.load(Ordering::Relaxed) <= self.remaining.load(Ordering::Relaxed)
    }

    /// The part `[Content_Types].xml` declares as the package's main document, by name or,
    /// for the part the package relationships name, by extension.
    pub(super) fn main_part(&mut self) -> Result<Option<String>, ParseError> {
        let Some(types) = self.text("[Content_Types].xml")? else {
            return Ok(None);
        };
        let kind = self.kind;
        let mut main = None;
        let mut extensions = Vec::new();
        elements(&types, kind, |element| {
            if !attr(element, "ContentType").is_some_and(|declared| {
                kind.main_types()
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(declared.trim()))
            }) {
                return false;
            }
            match element.local_name().as_ref() {
                "Override" => {
                    main = attr(element, "PartName")
                        .map(|name| name.trim_start_matches('/').to_owned());
                }
                "Default" => extensions.extend(attr(element, "Extension").map(Cow::into_owned)),
                _ => {}
            }
            main.is_some()
        })?;
        if main.is_some() || extensions.is_empty() {
            return Ok(main);
        }
        Ok(self
            .relationships("")?
            .parts("officeDocument")
            .find(|relationship| {
                relationship
                    .target
                    .rsplit_once('.')
                    .is_some_and(|(_, extension)| {
                        extensions
                            .iter()
                            .any(|declared| declared.eq_ignore_ascii_case(extension))
                    })
            })
            .map(|relationship| relationship.target.clone()))
    }

    /// Reads a part as text, or `None` when the package has no such part.
    pub(super) fn text(&mut self, name: &str) -> Result<Option<String>, ParseError> {
        let kind = self.kind;
        let Some(mut part) = self.part(name)? else {
            return Ok(None);
        };
        let reserved =
            usize::try_from(part.inner.size()).map_or(MAX_RESERVED, |size| size.min(MAX_RESERVED));
        let mut bytes = Vec::with_capacity(reserved);
        (&mut part)
            .take(MAX_PART + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| io_error(&error, kind))?;
        if bytes.len() as u64 > MAX_PART {
            return Err(ParseError::TooLarge);
        }
        decode(bytes).map(Some).ok_or(kind.invalid())
    }

    /// Streams a part's XML, or `None` when the package has no such part.
    pub(super) fn xml(&mut self, name: &str) -> Result<Option<Xml<'_, 'a>>, ParseError> {
        Ok(self
            .part(name)?
            .map(|part| Reader::from_reader(BufReader::with_capacity(1 << 16, part))))
    }

    /// The relationships of `part`, or none when it has no relationships part.
    pub(super) fn relationships(&mut self, part: &str) -> Result<Relationships, ParseError> {
        let (directory, file) = part.rsplit_once('/').unwrap_or(("", part));
        let name = if directory.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{directory}/_rels/{file}.rels")
        };
        let Some(xml) = self.text(&name)? else {
            return Ok(Relationships::default());
        };
        let mut relationships = Vec::new();
        elements(&xml, self.kind, |element| {
            if element.local_name().as_ref() == "Relationship"
                && let (Some(id), Some(kind), Some(target)) = (
                    attr(element, "Id"),
                    attr(element, "Type"),
                    attr(element, "Target"),
                )
            {
                let external = attr(element, "TargetMode")
                    .is_some_and(|mode| mode.eq_ignore_ascii_case("External"));
                relationships.push(Relationship {
                    id: id.into_owned(),
                    kind: kind.rsplit('/').next().unwrap_or_default().to_owned(),
                    target: if external {
                        target.into_owned()
                    } else {
                        resolve(directory, &target)
                    },
                    external,
                });
            }
            false
        })?;
        Ok(Relationships(relationships))
    }

    /// The size a part declares it inflates to, or `None` when the package has no such part.
    pub(super) fn declared_size(&self, name: &str) -> Option<u64> {
        let entry = self.archive.by_index_data(self.index(name)?).ok()?;
        Some(entry.size())
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.archive.index_for_name(name).or_else(|| {
            self.folded_names
                .get_or_init(|| {
                    let names = self.archive.file_names_raw().enumerate();
                    names
                        .map(|(index, name)| (name.to_ascii_lowercase(), index))
                        .collect()
                })
                .get(name.to_ascii_lowercase().as_bytes())
                .copied()
        })
    }

    fn part(&mut self, name: &str) -> Result<Option<Part<'_, 'a>>, ParseError> {
        let Some(index) = self.index(name) else {
            return Ok(None);
        };
        let file = self
            .archive
            .by_index(index)
            .map_err(|_| self.kind.invalid())?;
        if file.size() > self.remaining.load(Ordering::Relaxed) {
            return Err(ParseError::TooLarge);
        }
        self.largest.fetch_max(file.size(), Ordering::Relaxed);
        Ok(Some(Limited {
            inner: file,
            remaining: &self.remaining,
        }))
    }
}

/// Visits each element of `xml` until `visit` returns true.
fn elements(
    xml: &str,
    kind: Kind,
    mut visit: impl FnMut(&BytesStart<'_>) -> bool,
) -> Result<(), ParseError> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().map_err(|_| kind.invalid())? {
            Event::Start(element) | Event::Empty(element) if visit(&element) => return Ok(()),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Counts decompressed bytes against the package budget so a ZIP bomb fails fast.
pub(super) struct Limited<'p, R> {
    pub(in crate::formats) inner: R,
    pub(in crate::formats) remaining: &'p AtomicU64,
}

impl<R: Read> Read for Limited<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.remaining
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |remaining| {
                remaining.checked_sub(read as u64)
            })
            .map_err(|_| io::ErrorKind::FileTooLarge)?;
        Ok(read)
    }
}

fn io_error(error: &io::Error, kind: Kind) -> ParseError {
    if error.kind() == io::ErrorKind::FileTooLarge {
        ParseError::TooLarge
    } else {
        kind.invalid()
    }
}

/// An attribute's unescaped value, matched by local name so any namespace prefix works.
pub(super) fn attr<'e>(element: &'e BytesStart<'_>, name: &str) -> Option<Cow<'e, str>> {
    element
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
}

/// Appends the text of a character or predefined entity reference, or nothing for any other.
pub(super) fn push_reference(output: &mut String, reference: &BytesRef<'_>) {
    if let Ok(Some(char)) = reference.resolve_char_ref() {
        output.push(char);
    } else if let Some(text) = resolve_predefined_entity(reference) {
        output.push_str(text);
    }
}

/// Text as Markdown that shows it literally.
pub(super) fn escape(text: &str) -> String {
    let mut inline = Inline::default();
    inline.text(text, Emphasis::default());
    inline.finish()
}

/// A list item, numbered when it has a label.
pub(super) fn item(depth: u8, label: Option<String>, text: String) -> ListItem {
    ListItem {
        depth,
        ordered: label.is_some(),
        label,
        text,
    }
}

/// A list item on one line, after its label or a bullet.
pub(super) fn item_line(item: &ListItem) -> String {
    format!("{} {}", item.label.as_deref().unwrap_or("•"), item.text)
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

/// Decodes a part from UTF-8 or UTF-16, dropping a byte order mark.
fn decode(mut bytes: Vec<u8>) -> Option<String> {
    let utf16 = |big_endian: bool| {
        let units = bytes[2..].as_chunks::<2>().0.iter().map(|pair| {
            if big_endian {
                u16::from_be_bytes(*pair)
            } else {
                u16::from_le_bytes(*pair)
            }
        });
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .ok()
    };
    match bytes.get(..3) {
        Some([0xFF, 0xFE, _]) => utf16(false),
        Some([0xFE, 0xFF, _]) => utf16(true),
        Some([0xEF, 0xBB, 0xBF]) => {
            bytes.drain(..3);
            String::from_utf8(bytes).ok()
        }
        _ => String::from_utf8(bytes).ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationship_targets_resolve_against_the_source_directory() {
        assert_eq!(resolve("word", "media/image1.png"), "word/media/image1.png");
        assert_eq!(
            resolve("word", "../customXml/item1.xml"),
            "customXml/item1.xml"
        );
        assert_eq!(resolve("word", "/word/styles.xml"), "word/styles.xml");
        assert_eq!(resolve("", "word/document.xml"), "word/document.xml");
    }

    fn two_parts() -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in ["a.xml", "b.xml"] {
            writer.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut writer, &[b' '; 600]).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn parts_draw_on_one_budget_whatever_the_case_of_their_names() {
        let bytes = two_parts();
        let mut package = Package::open(&bytes, Kind::Docx).unwrap();
        package.remaining.store(1000, Ordering::Relaxed);
        assert_eq!(package.text("a.xml"), Ok(Some(" ".repeat(600))));
        assert_eq!(package.text("B.XML"), Err(ParseError::TooLarge));
        assert_eq!(package.text("missing.xml"), Ok(None));
    }

    #[test]
    fn a_fork_reads_against_a_budget_of_its_own() {
        let bytes = two_parts();
        let mut package = Package::open(&bytes, Kind::Docx).unwrap();
        package.remaining.store(1000, Ordering::Relaxed);
        let mut fork = package.fork();
        assert_eq!(fork.text("a.xml"), Ok(Some(" ".repeat(600))));
        assert!(!fork.fits_in_any_order());
        assert_eq!(fork.text("b.xml"), Err(ParseError::TooLarge));
        assert_eq!(package.text("b.xml"), Ok(Some(" ".repeat(600))));
        package.remaining.store(1300, Ordering::Relaxed);
        let fork = package.fork();
        assert_eq!(fork.clone().text("a.xml"), Ok(Some(" ".repeat(600))));
        assert!(fork.fits_in_any_order());
    }

    #[test]
    fn streams_stop_at_the_budget() {
        let remaining = AtomicU64::new(10);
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
    fn parts_decode_from_utf8_and_utf16() {
        assert_eq!(
            decode(b"\xEF\xBB\xBF<a/>".to_vec()),
            Some("<a/>".to_owned())
        );
        assert_eq!(
            decode(b"\xFF\xFE<\0a\0/\0>\0".to_vec()),
            Some("<a/>".to_owned())
        );
        assert_eq!(decode(vec![0xC3]), None);
    }
}
