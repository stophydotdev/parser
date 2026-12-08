use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::atomic::AtomicU64;

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use zip::ZipArchive;

use super::ooxml::{Limited, MAX_INFLATED, MAX_PART, attr};
use super::{html, odf, properties};
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, decode, render};

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// Recognizes an EPUB by the `mimetype` entry the format requires first in the archive.
pub(super) fn detect(bytes: &[u8]) -> bool {
    odf::package::leading_mimetype(bytes) == Some("application/epub+zip")
}

/// Converts each document of the reading order (the spine) to one page.
pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ExtractError::InvalidEpub)?;
    let remaining = AtomicU64::new(MAX_INFLATED);
    let container = part(&mut archive, "META-INF/container.xml", &remaining)?;
    let package_path =
        attribute(&container, "rootfile", "full-path").ok_or(ExtractError::InvalidEpub)?;
    let package = part(&mut archive, &package_path, &remaining)?;
    let directory = package_path
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let chapters = spine(&package, directory);
    let wanted = super::wanted(options.pages, chapters.len())?;
    let pages = wanted
        .map(|number| {
            let path = chapters.get(number - 1).ok_or(ExtractError::InvalidEpub)?;
            let xhtml = part(&mut archive, path, &remaining)?;
            let blocks = html::fragment(&decode::html_text(&xhtml, None));
            Ok(ExtractedPage::new(number, render::markdown(&blocks)))
        })
        .collect::<Result<Vec<_>, ExtractError>>()?;
    let mut document = ExtractedDocument::new(chapters.len(), pages);
    document.metadata = properties::read(&package);
    document.metadata.published = document.metadata.modified.take();
    Ok(document)
}

fn part(
    archive: &mut Archive<'_>,
    name: &str,
    remaining: &AtomicU64,
) -> Result<Vec<u8>, ExtractError> {
    let file = archive
        .by_name(name)
        .map_err(|_| ExtractError::InvalidEpub)?;
    let mut bytes = Vec::new();
    Limited {
        inner: file,
        remaining,
    }
    .take(MAX_PART + 1)
    .read_to_end(&mut bytes)
    .map_err(|_| ExtractError::TooLarge)?;
    if bytes.len() as u64 > MAX_PART {
        return Err(ExtractError::TooLarge);
    }
    Ok(bytes)
}

/// The value of `name` on the first `element`, matched by local names.
fn attribute(xml: &[u8], element: &str, name: &str) -> Option<String> {
    let mut reader = Reader::from_reader(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) | Event::Empty(start)
                if start.local_name().into_inner() == element =>
            {
                return attr(&start, name).map(Cow::into_owned);
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// The archive paths of the spine's documents, in reading order.
fn spine(package: &[u8], directory: &str) -> Vec<String> {
    let mut reader = Reader::from_reader(package);
    let mut manifest = HashMap::new();
    let mut order = Vec::new();
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(start) | Event::Empty(start) => match start.local_name().into_inner() {
                "item" => {
                    if let (Some(id), Some(href)) = (attr(&start, "id"), attr(&start, "href")) {
                        manifest.insert(id.into_owned(), href.into_owned());
                    }
                }
                "itemref" if attr(&start, "linear").as_deref() != Some("no") => {
                    order.extend(attr(&start, "idref").map(Cow::into_owned));
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    order
        .iter()
        .filter_map(|id| manifest.get(id))
        .map(|href| {
            let href = href
                .split('#')
                .next()
                .unwrap_or_default()
                .replace("%20", " ");
            if directory.is_empty() {
                href
            } else {
                format!("{directory}/{href}")
            }
        })
        .collect()
}
