use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::xml::{attr, next};
use crate::ExtractError;

/// The most XML the parser inflates from one package, across all parts.
const MAX_INFLATED: u64 = 256 << 20;
/// The most memory reserved up front for a part, whatever size its header claims.
const MAX_RESERVED: usize = 16 << 20;

const MAIN_DOCUMENT_TYPES: [&str; 4] = [
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
    "application/vnd.ms-word.document.macroEnabled.main+xml",
    "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
];

/// An Open Packaging Conventions ZIP whose parts are read against one inflation budget.
pub(super) struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    budget: u64,
}

impl<'a> Package<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, ExtractError> {
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ExtractError::InvalidDocx)?;
        Ok(Self {
            archive,
            budget: MAX_INFLATED,
        })
    }

    /// Names the WordprocessingML main document part, if the package declares one.
    pub(super) fn main_document(&mut self) -> Result<Option<String>, ExtractError> {
        let Some(types) = self.part("[Content_Types].xml")? else {
            return Ok(None);
        };
        let mut reader = Reader::from_str(&types);
        loop {
            match next(&mut reader)? {
                Event::Start(element) | Event::Empty(element)
                    if element.local_name().as_ref() == "Override"
                        && attr(&element, "ContentType")
                            .is_some_and(|kind| MAIN_DOCUMENT_TYPES.contains(&kind.as_ref())) =>
                {
                    if let Some(name) = attr(&element, "PartName") {
                        return Ok(Some(name.trim_start_matches('/').to_owned()));
                    }
                }
                Event::Eof => return Ok(None),
                _ => {}
            }
        }
    }

    /// Reads a part as text, or `None` when the package has no such part.
    pub(super) fn part(&mut self, name: &str) -> Result<Option<String>, ExtractError> {
        let index = self.archive.index_for_name(name).or_else(|| {
            self.archive
                .file_names()
                .position(|entry| entry.is_ok_and(|entry| entry.eq_ignore_ascii_case(name)))
        });
        let Some(index) = index else {
            return Ok(None);
        };
        let mut file = self
            .archive
            .by_index(index)
            .map_err(|_| ExtractError::InvalidDocx)?;
        if file.size() > self.budget {
            return Err(ExtractError::TooLarge);
        }
        let capacity = usize::try_from(file.size()).map_err(|_| ExtractError::TooLarge)?;
        let mut bytes = Vec::with_capacity(capacity.min(MAX_RESERVED));
        (&mut file)
            .take(self.budget + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ExtractError::InvalidDocx)?;
        let length = bytes.len() as u64;
        if length > self.budget {
            return Err(ExtractError::TooLarge);
        }
        self.budget -= length;
        decode(bytes).map(Some)
    }

    /// Reads the relationships of `part`, or none when it has no relationships part.
    pub(super) fn relationships(&mut self, part: &str) -> Result<Relationships, ExtractError> {
        let (directory, file) = part.rsplit_once('/').unwrap_or(("", part));
        let name = if directory.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{directory}/_rels/{file}.rels")
        };
        let Some(xml) = self.part(&name)? else {
            return Ok(Relationships::default());
        };
        let mut relationships = HashMap::new();
        let mut reader = Reader::from_str(&xml);
        loop {
            match next(&mut reader)? {
                Event::Start(element) | Event::Empty(element)
                    if element.local_name().as_ref() == "Relationship" =>
                {
                    let (Some(id), Some(kind), Some(target)) = (
                        attr(&element, "Id"),
                        attr(&element, "Type"),
                        attr(&element, "Target"),
                    ) else {
                        continue;
                    };
                    let external = attr(&element, "TargetMode")
                        .is_some_and(|mode| mode.eq_ignore_ascii_case("External"));
                    let target = if external {
                        target.into_owned()
                    } else {
                        resolve(directory, &target)
                    };
                    let kind = kind.rsplit('/').next().unwrap_or_default().to_owned();
                    relationships.insert(
                        id.into_owned(),
                        Relationship {
                            kind,
                            target,
                            external,
                        },
                    );
                }
                Event::Eof => return Ok(Relationships(relationships)),
                _ => {}
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Relationships(HashMap<String, Relationship>);

#[derive(Debug)]
struct Relationship {
    kind: String,
    target: String,
    external: bool,
}

impl Relationships {
    /// The package path of the first internal relationship of `kind`, such as `styles`.
    pub(super) fn part(&self, kind: &str) -> Option<&str> {
        self.0
            .values()
            .find(|relationship| !relationship.external && relationship.kind == kind)
            .map(|relationship| relationship.target.as_str())
    }

    /// The URL of an external relationship, such as a hyperlink.
    pub(super) fn external(&self, id: &str) -> Option<&str> {
        self.0
            .get(id)
            .filter(|relationship| relationship.external)
            .map(|relationship| relationship.target.as_str())
    }
}

fn resolve(directory: &str, target: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    let relative = if let Some(absolute) = target.strip_prefix('/') {
        absolute
    } else {
        segments.extend(directory.split('/').filter(|segment| !segment.is_empty()));
        target
    };
    for segment in relative.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    segments.join("/")
}

fn decode(bytes: Vec<u8>) -> Result<String, ExtractError> {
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
            .map_err(|_| ExtractError::InvalidDocx)
    };
    match bytes.get(..3) {
        Some([0xFF, 0xFE, _]) => utf16(false),
        Some([0xFE, 0xFF, _]) => utf16(true),
        Some([0xEF, 0xBB, 0xBF]) => {
            String::from_utf8(bytes[3..].to_vec()).map_err(|_| ExtractError::InvalidDocx)
        }
        _ => String::from_utf8(bytes).map_err(|_| ExtractError::InvalidDocx),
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

    #[test]
    fn parts_draw_on_one_inflation_budget() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in ["a.xml", "b.xml"] {
            writer.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut writer, &[b' '; 600]).unwrap();
        }
        let bytes = writer.finish().unwrap().into_inner();
        let mut package = Package::open(&bytes).unwrap();
        package.budget = 1000;
        assert_eq!(
            package
                .part("a.xml")
                .map(|part| part.map(|text| text.len())),
            Ok(Some(600))
        );
        assert_eq!(
            package.part("A.XML").map(|part| part.is_some()),
            Err(ExtractError::TooLarge)
        );
        assert_eq!(package.part("missing.xml"), Ok(None));
    }

    #[test]
    fn parts_decode_from_utf8_and_utf16() {
        assert_eq!(decode(b"\xEF\xBB\xBF<a/>".to_vec()), Ok("<a/>".to_owned()));
        assert_eq!(
            decode(b"\xFF\xFE<\0a\0/\0>\0".to_vec()),
            Ok("<a/>".to_owned())
        );
        assert_eq!(decode(vec![0xC3]), Err(ExtractError::InvalidDocx));
    }
}
