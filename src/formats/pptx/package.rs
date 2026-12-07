use std::io::{Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use zip::ZipArchive;

use super::xml::{Node, Xml, attr, local};
use crate::ExtractError;

const MAX_PART_BYTES: u64 = 64 << 20;
const MAX_TOTAL_BYTES: u64 = 512 << 20;

const PRESENTATION_TYPES: [&str; 6] = [
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
    "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
    "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
    "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
    "application/vnd.ms-powerpoint.slideshow.macroEnabled.main+xml",
    "application/vnd.ms-powerpoint.template.macroEnabled.main+xml",
];

/// An Office Open XML package. Clones share one budget for decompressed bytes.
#[derive(Clone)]
pub(super) struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    decompressed: Arc<AtomicU64>,
}

#[derive(Debug)]
pub(super) struct Relationship {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub external: bool,
}

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        if !bytes.starts_with(b"PK\x03\x04") {
            return None;
        }
        Some(Self {
            archive: ZipArchive::new(Cursor::new(bytes)).ok()?,
            decompressed: Arc::default(),
        })
    }

    /// The part name of the main presentation, if the package declares one.
    pub fn presentation(&mut self) -> Result<Option<String>, ExtractError> {
        let Some(types) = self.read("[Content_Types].xml")? else {
            return Ok(None);
        };
        let mut xml = Xml::new(&types);
        while let Ok(node) = xml.next() {
            match node {
                Node::Open(element) | Node::Leaf(element)
                    if local(&element) == "Override"
                        && attr(&element, "ContentType").is_some_and(|kind| {
                            PRESENTATION_TYPES
                                .iter()
                                .any(|known| known.eq_ignore_ascii_case(kind.trim()))
                        }) =>
                {
                    return Ok(attr(&element, "PartName")
                        .map(|name| name.trim_start_matches('/').to_owned()));
                }
                Node::Eof => break,
                _ => {}
            }
        }
        Ok(None)
    }

    /// Reads a part as text, or `None` when it is missing or unreadable.
    pub fn read(&mut self, name: &str) -> Result<Option<String>, ExtractError> {
        let index = self.archive.index_for_name(name).or_else(|| {
            self.archive
                .file_names()
                .position(|candidate| candidate.is_ok_and(|c| c.eq_ignore_ascii_case(name)))
        });
        let Some(Ok(file)) = index.map(|index| self.archive.by_index(index)) else {
            return Ok(None);
        };
        if file.size() > MAX_PART_BYTES {
            return Err(ExtractError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(usize::try_from(file.size()).unwrap_or(0));
        if file
            .take(MAX_PART_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return Ok(None);
        }
        let size = bytes.len() as u64;
        if size > MAX_PART_BYTES
            || self.decompressed.fetch_add(size, Ordering::Relaxed) + size > MAX_TOTAL_BYTES
        {
            return Err(ExtractError::TooLarge);
        }
        let text = String::from_utf8(bytes).ok();
        Ok(text.map(|text| match text.strip_prefix('\u{feff}') {
            Some(stripped) => stripped.to_owned(),
            None => text,
        }))
    }

    /// The relationships of a part, with targets resolved to part names.
    pub fn relationships(&mut self, part: &str) -> Result<Vec<Relationship>, ExtractError> {
        let (directory, file) = part.rsplit_once('/').unwrap_or(("", part));
        let path = if directory.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{directory}/_rels/{file}.rels")
        };
        let Some(text) = self.read(&path)? else {
            return Ok(Vec::new());
        };
        let mut relationships = Vec::new();
        let mut xml = Xml::new(&text);
        while let Ok(node) = xml.next() {
            match node {
                Node::Open(element) | Node::Leaf(element) if local(&element) == "Relationship" => {
                    let (Some(id), Some(kind), Some(target)) = (
                        attr(&element, "Id"),
                        attr(&element, "Type"),
                        attr(&element, "Target"),
                    ) else {
                        continue;
                    };
                    let external = attr(&element, "TargetMode")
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
                Node::Eof => break,
                _ => {}
            }
        }
        Ok(relationships)
    }
}

fn resolve(directory: &str, target: &str) -> String {
    let mut segments: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        directory.split('/').filter(|s| !s.is_empty()).collect()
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

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn resolves_relative_and_absolute_targets() {
        assert_eq!(
            resolve("ppt/slides", "../slideLayouts/slideLayout2.xml"),
            "ppt/slideLayouts/slideLayout2.xml"
        );
        assert_eq!(resolve("ppt", "slides/slide1.xml"), "ppt/slides/slide1.xml");
        assert_eq!(resolve("ppt/slides", "/ppt/media/a.png"), "ppt/media/a.png");
    }
}
