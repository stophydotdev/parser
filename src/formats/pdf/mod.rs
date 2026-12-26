mod blocks;
mod breaks;
mod contain;
mod headings;
mod info;
mod lines;
mod marked;
mod page;
mod read;
mod replacement;
mod scan;
mod streams;
mod tables;
mod tags;
mod tree;
mod unicode;

use pdf_oxide::{Error, PdfDocument};
use rayon::prelude::*;

use crate::{Document, Page, ParseError, ParseOptions, render};
use contain::{caught, contained};
use read::{Content, Reader};
use tags::Tags;

pub(super) fn extract(pdf: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    caught(|| pages(pdf, options)).unwrap_or(Err(ParseError::InvalidPdf))
}

pub(super) fn page_count(pdf: &[u8]) -> Result<usize, ParseError> {
    contained(|| {
        let document = read::open(pdf, &Tags::default())?;
        if !tree::has_count(&document) {
            tree::recover(&document);
        }
        counted(&document)
    })
}

/// Pages that cannot be read are left out and mark the document as truncated. It fails only
/// when none of the pages asked for can be read.
fn pages(pdf: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages, stop, .. } = options;
    let pdf = streams::repaired(pdf, stop.as_ref())?;
    let reader = Reader::new(&pdf, stop.clone())?;
    let numbers: Vec<usize> = super::wanted(pages, reader.total_pages)?.collect();
    let mut lost = None;
    let mut contents = Vec::with_capacity(numbers.len());
    for page in reader.pages(&numbers) {
        match page {
            Ok(content) => contents.push(content),
            Err(error @ ParseError::PageFailed { .. }) => lost = lost.or(Some(error)),
            Err(error) => return Err(error),
        }
    }
    let truncated = lost.is_some();
    if let Some(error) = lost.filter(|_| contents.is_empty()) {
        return Err(if reader.panicked() {
            ParseError::InvalidPdf
        } else {
            error
        });
    }
    let fonts = headings::Fonts::new(contents.iter().map(|content| &content.styles));
    let pages = contents
        .into_par_iter()
        .map(|content| {
            crate::stop::check(stop.as_ref())?;
            markdown(&content, &fonts)
        })
        .collect::<Result<_, ParseError>>()?;
    let mut extracted = Document::new(reader.total_pages, pages);
    extracted.metadata = reader.metadata;
    extracted.truncated = truncated;
    Ok(extracted)
}

fn markdown(content: &Content, fonts: &headings::Fonts) -> Result<Page, ParseError> {
    let headings = headings::detect(&content.lines, fonts, content.bounds);
    let blocks = blocks::blocks(&content.lines, &content.tables, &headings);
    let mut page = Page::new(content.number, render::markdown(&blocks)?);
    page.ocr = content.ocr;
    Ok(page)
}

fn counted(document: &PdfDocument) -> Result<usize, ParseError> {
    document.page_count().map_err(|error| open_error(&error))
}

fn open_error(error: &Error) -> ParseError {
    match error {
        Error::EncryptedPdf => ParseError::Protected,
        _ => ParseError::InvalidPdf,
    }
}
