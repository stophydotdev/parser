mod blocks;
mod headings;
mod info;
mod lines;
mod page;
mod scan;
mod tables;

use pdf_oxide::{Error, PdfDocument};
use rayon::prelude::*;

use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, Ocr, render};

pub(super) fn extract(
    pdf: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages, .. } = options;
    let document = open(pdf)?;
    let total_pages = document.page_count().map_err(|error| open_error(&error))?;
    let pages = super::wanted(pages, total_pages)?;

    let read = |document: &PdfDocument, number: usize| {
        let failed = |error: Error| match error {
            Error::EncryptedPdf => ExtractError::Protected,
            _ => ExtractError::PageFailed { page: number },
        };
        let spans = page::spans(document, number - 1).map_err(failed)?;
        let ocr = if spans.is_empty() {
            scan::ocr(document, number - 1)
        } else {
            Ocr::NotNeeded
        };
        let drawing = tables::drawing(document, number - 1).map_err(failed)?;
        let bounds = document
            .get_page_media_box(number - 1)
            .ok()
            .map(|(_, bottom, _, top)| (bottom, top));
        Ok((number, lines::lines(spans), drawing, bounds, ocr))
    };
    let pages: Vec<Result<_, ExtractError>> = if pages.start() == pages.end() {
        pages.map(|number| read(&document, number)).collect()
    } else {
        pages
            .into_par_iter()
            .map_init(
                || open(pdf),
                |copy, number| match copy {
                    Ok(copy) => read(copy, number),
                    Err(_) => Err(ExtractError::PageFailed { page: number }),
                },
            )
            .collect()
    };
    let pages = pages.into_iter().collect::<Result<Vec<_>, _>>()?;
    let fonts = headings::Fonts::new(pages.iter().flat_map(|(_, lines, _, _, _)| lines));
    let pages = pages
        .into_par_iter()
        .map(|(number, lines, drawing, bounds, ocr)| {
            let tables = tables::detect(&lines, &drawing);
            let headings = headings::detect(&lines, &fonts, bounds);
            let mut page = ExtractedPage::new(
                number,
                render::markdown(&blocks::blocks(&lines, &tables, &headings)),
            );
            page.ocr = ocr;
            page
        })
        .collect();
    let mut extracted = ExtractedDocument::new(total_pages, pages);
    extracted.metadata = info::metadata(&document);
    Ok(extracted)
}

/// Opens and unlocks a PDF. Every thread reading pages opens its own copy, because pdf_oxide
/// returns different text from run to run when threads share one document.
fn open(pdf: &[u8]) -> Result<PdfDocument, ExtractError> {
    let document = PdfDocument::from_bytes(pdf.to_vec()).map_err(|error| open_error(&error))?;
    if document.is_encrypted()
        && (!matches!(document.authenticate(b""), Ok(true))
            || document
                .permissions()
                .is_some_and(|permissions| !permissions.copy))
    {
        return Err(ExtractError::Protected);
    }
    Ok(document)
}

fn open_error(error: &Error) -> ExtractError {
    match error {
        Error::EncryptedPdf => ExtractError::Protected,
        _ => ExtractError::InvalidPdf,
    }
}
