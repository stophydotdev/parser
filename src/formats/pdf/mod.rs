mod blocks;
mod contain;
mod headings;
mod info;
mod lines;
mod page;
mod scan;
mod tables;
mod tags;
mod tree;
mod unicode;

use std::sync::Mutex;

use pdf_oxide::{Error, PdfDocument};
use rayon::prelude::*;

use crate::{Document, Page, ParseError, ParseOptions, render};
use contain::{caught, contained};

pub(super) fn extract(pdf: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    caught(|| pages(pdf, options)).unwrap_or(Err(ParseError::InvalidPdf))
}

pub(super) fn page_count(pdf: &[u8]) -> Result<usize, ParseError> {
    contained(|| {
        let document = open(pdf)?;
        if !tree::has_count(&document) {
            tree::recover(&document);
        }
        counted(&document)
    })
}

fn pages(pdf: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages, stop, .. } = options;
    let (pdf, most_copies) = tags::without_unused_tree(unicode::repaired(pdf));
    let pdf = &*pdf;
    let (document, damaged, total_pages, metadata) = contained(|| {
        let document = open(pdf)?;
        let damaged = !tree::is_whole(&document);
        if damaged {
            tree::recover(&document);
        }
        let total_pages = counted(&document)?;
        let metadata = info::metadata(&document);
        Ok((document, damaged, total_pages, metadata))
    })?;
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
    let numbers: Vec<usize> = pages.collect();
    let copies = if damaged {
        1
    } else {
        most_copies.min(rayon::current_num_threads())
    };
    let per_copy = numbers.len().div_ceil(copies).max(1);
    let opened = Mutex::new(Some(document));
    let pages: Vec<Result<Vec<_>, ParseError>> = numbers
        .par_chunks(per_copy)
        .map(|numbers| {
            contained(|| {
                let opened = opened.lock().ok().and_then(|mut opened| opened.take());
                let document = match opened {
                    Some(document) => document,
                    None => open(pdf).map_err(|_| ParseError::PageFailed { page: numbers[0] })?,
                };
                numbers
                    .iter()
                    .map(|&number| read(&document, number))
                    .collect()
            })
        })
        .collect();
    let pages = pages
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let fonts = headings::Fonts::new(pages.iter().flat_map(|(_, lines, _, _, _)| lines));
    let pages = pages
        .into_par_iter()
        .map(|(number, lines, drawing, bounds, ocr)| {
            crate::stop::check(stop.as_ref())?;
            let tables = tables::detect(&lines, &drawing);
            let headings = headings::detect(&lines, &fonts, bounds);
            let mut page = Page::new(
                number,
                render::markdown(&blocks::blocks(&lines, &tables, &headings))?,
            );
            page.ocr = ocr;
            Ok(page)
        })
        .collect::<Result<_, ParseError>>()?;
    let mut extracted = Document::new(total_pages, pages);
    extracted.metadata = metadata;
    Ok(extracted)
}

/// Every thread reading pages opens its own copy, because pdf_oxide returns different text
/// from run to run when threads share one document.
fn open(pdf: &[u8]) -> Result<PdfDocument, ParseError> {
    let mut document = PdfDocument::from_bytes(pdf.to_vec()).map_err(|error| open_error(&error))?;
    document.source_bytes = Vec::new();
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

fn counted(document: &PdfDocument) -> Result<usize, ParseError> {
    document.page_count().map_err(|error| open_error(&error))
}

fn open_error(error: &Error) -> ParseError {
    match error {
        Error::EncryptedPdf => ParseError::Protected,
        _ => ParseError::InvalidPdf,
    }
}
