mod blocks;
mod headings;
mod info;
mod lines;
mod page;
mod scan;
mod tables;

use std::sync::atomic::{AtomicBool, Ordering};

use pdf_oxide::{Error, PdfDocument};
use rayon::prelude::*;

use crate::{Document, Page, ParseError, ParseOptions, render};

pub(super) fn extract(pdf: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages, stop, .. } = options;
    let document = open(pdf)?;
    let total_pages = document.page_count().map_err(|error| open_error(&error))?;
    let pages = super::wanted(pages, total_pages)?;

    let read = |document: &PdfDocument, number: usize| {
        crate::stop::check(stop.as_ref())?;
        let failed = |error: Error| match error {
            Error::EncryptedPdf => ParseError::Protected,
            _ => ParseError::PageFailed { page: number },
        };
        let spans = page::spans(document, number - 1).map_err(failed)?;
        let ocr = scan::ocr(document, number - 1, &spans);
        let drawing = tables::drawing(document, number - 1).map_err(failed)?;
        let bounds = document
            .get_page_media_box(number - 1)
            .ok()
            .map(|(_, bottom, _, top)| (bottom, top));
        Ok((number, lines::lines(spans), drawing, bounds, ocr))
    };
    let pages: Vec<Result<_, ParseError>> = if pages.start() == pages.end() {
        pages.map(|number| read(&document, number)).collect()
    } else {
        let pages = *pages.start()..*pages.end() + 1;
        let per_copy = pages.len().div_ceil(rayon::current_num_threads());
        let claimed = AtomicBool::new(false);
        pages
            .into_par_iter()
            .with_min_len(per_copy)
            .map_init(
                || {
                    if claimed.swap(true, Ordering::Relaxed) {
                        open(pdf).map(Some)
                    } else {
                        Ok(None)
                    }
                },
                |copy, number| match copy {
                    Ok(copy) => read(copy.as_ref().unwrap_or(&document), number),
                    Err(_) => Err(ParseError::PageFailed { page: number }),
                },
            )
            .collect()
    };
    let pages = pages.into_iter().collect::<Result<Vec<_>, _>>()?;
    let fonts = headings::Fonts::new(pages.iter().flat_map(|(_, lines, _, _, _)| lines));
    let pages = pages
        .into_par_iter()
        .map(|(number, lines, drawing, bounds, ocr)| {
            crate::stop::check(stop.as_ref())?;
            let tables = tables::detect(&lines, &drawing);
            let headings = headings::detect(&lines, &fonts, bounds);
            let mut page = Page::new(
                number,
                render::markdown(&blocks::blocks(&lines, &tables, &headings)),
            );
            page.ocr = ocr;
            Ok(page)
        })
        .collect::<Result<_, ParseError>>()?;
    let mut extracted = Document::new(total_pages, pages);
    extracted.metadata = info::metadata(&document);
    Ok(extracted)
}

/// The number of pages in the page tree, without reading any page.
pub(super) fn page_count(pdf: &[u8]) -> Result<usize, ParseError> {
    open(pdf)?.page_count().map_err(|error| open_error(&error))
}

/// Opens and unlocks a PDF. Every thread reading pages opens its own copy, because pdf_oxide
/// returns different text from run to run when threads share one document. Rayon makes a copy
/// for every piece it splits the pages into, and opening can take a second, so the pages split
/// into no more pieces than there are threads, and one piece reads the document already
/// open, which no other thread touches until every page is read.
fn open(pdf: &[u8]) -> Result<PdfDocument, ParseError> {
    let document = PdfDocument::from_bytes(pdf.to_vec()).map_err(|error| open_error(&error))?;
    if document.is_encrypted()
        && (!matches!(document.authenticate(b""), Ok(true))
            || document
                .permissions()
                .is_some_and(|permissions| !permissions.copy))
    {
        return Err(ParseError::Protected);
    }
    Ok(document)
}

fn open_error(error: &Error) -> ParseError {
    match error {
        Error::EncryptedPdf => ParseError::Protected,
        _ => ParseError::InvalidPdf,
    }
}
