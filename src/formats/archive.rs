use std::borrow::Cow;
use std::io::{Cursor, Read};
use std::ops::RangeInclusive;
use std::sync::atomic::AtomicU64;

use zip::ZipArchive;

use super::Format;
use super::ooxml::{Limited, MAX_INFLATED, MAX_PART};
use crate::decode::{self, Body};
use crate::{Document, Page, ParseError, ParseOptions};

/// Files read from one archive, so a listing of millions of entries stays cheap.
pub(super) const MAX_FILES: usize = 10_000;

/// Converts each document in a ZIP archive, in archive order, as [`Gathered`] describes.
pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|_| ParseError::InvalidArchive)?;
    let mut gathered = Gathered::default();
    for index in 0..archive.len().min(MAX_FILES) {
        crate::stop::check(options.stop.as_ref())?;
        let Ok(file) = archive.by_index(index) else {
            continue;
        };
        if !file.is_file() {
            continue;
        }
        let name = file.name().map(Cow::into_owned).unwrap_or_default();
        let mut inner = Vec::new();
        Limited {
            inner: file,
            remaining: &gathered.remaining,
        }
        .take(MAX_PART + 1)
        .read_to_end(&mut inner)
        .map_err(|_| ParseError::TooLarge)?;
        if inner.len() as u64 > MAX_PART {
            return Err(ParseError::TooLarge);
        }
        if let Ok(body) = decode::body(&inner) {
            let member = ParseOptions {
                stop: options.stop.clone(),
                ..ParseOptions::default()
            };
            gathered.add(&name, &body, member)?;
        }
    }
    gathered.truncated |= (MAX_FILES..archive.len())
        .any(|index| archive.by_index_raw(index).is_ok_and(|file| file.is_file()));
    gathered.finish(options.pages)
}

/// The pages of the files in an archive. Every page of a file keeps its order, numbered on
/// from the previous file's, and the file's first page opens with its name as a heading.
/// Archives inside the archive, and files no reader recognizes, add nothing.
pub(super) struct Gathered {
    pages: Vec<Page>,
    /// Whether a limit left out files of the archive or part of a file.
    pub(super) truncated: bool,
    /// What is left of the archive's budget for decompressed bytes, which compressed files
    /// inside it also draw on.
    pub(super) remaining: AtomicU64,
}

impl Default for Gathered {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            truncated: false,
            remaining: AtomicU64::new(MAX_INFLATED),
        }
    }
}

impl Gathered {
    /// Converts one file, already decoded, and adds its pages under `name`. Fails when the
    /// archive's budget or a limit of the file's reader runs out, a selector in `options` is
    /// invalid, or `options` stops. A file its reader finds unreadable adds nothing.
    pub(super) fn add(
        &mut self,
        name: &str,
        body: &Body<'_>,
        options: ParseOptions,
    ) -> Result<(), ParseError> {
        if let Cow::Owned(expanded) = &body.bytes {
            let remaining = self.remaining.get_mut();
            *remaining = remaining
                .checked_sub(expanded.len() as u64)
                .ok_or(ParseError::TooLarge)?;
        }
        let format = match Format::sniff(&body.bytes, body.content_type) {
            None | Some(Format::Zip | Format::Tar | Format::Warc) => return Ok(()),
            Some(format) => format,
        };
        let options = ParseOptions {
            input_format: Some(format),
            ..options
        };
        let document = match super::read(&body.bytes, body.content_type, options) {
            Ok(document) => document,
            Err(
                error @ (ParseError::InvalidSelector { .. }
                | ParseError::Stopped
                | ParseError::TooLarge
                | ParseError::OutputTooLarge { .. }),
            ) => return Err(error),
            Err(_) => return Ok(()),
        };
        self.truncated |= document.truncated;
        for (index, mut page) in document.pages.into_iter().enumerate() {
            if index == 0 {
                page.markdown = format!("# {}\n\n{}", escape(name), page.markdown);
            }
            page.markdown.truncate(page.markdown.trim_end().len());
            page.number = self.pages.len() + 1;
            self.pages.push(page);
        }
        Ok(())
    }

    /// The pages gathered, keeping those in the requested range.
    pub(super) fn finish(
        mut self,
        pages: Option<RangeInclusive<usize>>,
    ) -> Result<Document, ParseError> {
        let total = self.pages.len();
        let wanted = super::wanted(pages, total)?;
        self.pages.retain(|page| wanted.contains(&page.number));
        let mut document = Document::new(total, self.pages);
        document.truncated = self.truncated;
        Ok(document)
    }
}

fn escape(path: &str) -> String {
    let mut inline = crate::render::Inline::default();
    inline.text(path, crate::render::Emphasis::default());
    inline.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_files_draw_on_the_archive_budget() {
        let mut gathered = Gathered {
            remaining: AtomicU64::new(10),
            ..Gathered::default()
        };
        let body = |bytes: &[u8]| Body {
            bytes: Cow::Owned(bytes.to_vec()),
            content_type: None,
            status: None,
        };
        let options = ParseOptions::default;
        assert_eq!(gathered.add("a.txt", &body(b"hello"), options()), Ok(()));
        assert_eq!(
            gathered.add("b.txt", &body(b"world!"), options()),
            Err(ParseError::TooLarge)
        );
        assert_eq!(gathered.finish(None).unwrap().pages.len(), 1);
    }
}
