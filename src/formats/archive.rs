use std::io::{Cursor, Read};
use std::sync::atomic::AtomicU64;

use zip::ZipArchive;

use super::Format;
use super::ooxml::{Limited, MAX_INFLATED, MAX_PART};
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage};

/// Files read from one archive, so a listing of millions of entries stays cheap.
const MAX_FILES: usize = 10_000;

/// Converts each document in a ZIP archive, in archive order. Every page of a file keeps its
/// order, numbered on from the previous file's, and the file's first page opens with its path
/// as a heading. Archives inside the archive, and files no reader recognizes, are skipped.
pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|_| ExtractError::InvalidArchive)?;
    let remaining = AtomicU64::new(MAX_INFLATED);
    let mut pages = Vec::new();
    for index in 0..archive.len().min(MAX_FILES) {
        let Ok(file) = archive.by_index(index) else {
            continue;
        };
        if !file.is_file() {
            continue;
        }
        let name = file
            .name()
            .map(std::borrow::Cow::into_owned)
            .unwrap_or_default();
        let mut inner = Vec::new();
        Limited {
            inner: file,
            remaining: &remaining,
        }
        .take(MAX_PART + 1)
        .read_to_end(&mut inner)
        .map_err(|_| ExtractError::TooLarge)?;
        if inner.len() as u64 > MAX_PART {
            return Err(ExtractError::TooLarge);
        }
        if matches!(Format::detect(&inner), None | Some(Format::Zip)) {
            continue;
        }
        let Ok(document) = super::extract(&inner, ExtractOptions::default()) else {
            continue;
        };
        for (index, page) in document.pages.into_iter().enumerate() {
            let markdown = match index {
                0 => format!("# {}\n\n{}", escape(&name), page.markdown),
                _ => page.markdown,
            };
            pages.push(ExtractedPage::new(
                pages.len() + 1,
                markdown.trim_end().to_owned(),
            ));
        }
    }
    let total = pages.len();
    let wanted = super::wanted(options.pages, total)?;
    pages.retain(|page| wanted.contains(&page.number));
    Ok(ExtractedDocument::new(total, pages))
}

fn escape(path: &str) -> String {
    let mut inline = crate::render::Inline::default();
    inline.text(path, crate::render::Emphasis::default());
    inline.finish()
}
