mod blocks;
mod headings;
mod lines;
mod nesting;
mod page;
mod tables;

use pdf_oxide::{Error, PdfDocument};
use rayon::prelude::*;

use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Whether the bytes carry the `%PDF-` signature in their first kilobyte, as PDF readers
/// require. pdf_oxide would otherwise rebuild a cross-reference table from any bytes, and
/// that rebuild is quadratic in object size, so a misnamed archive can take minutes.
pub(super) fn detect(bytes: &[u8]) -> bool {
    memchr::memmem::find(&bytes[..bytes.len().min(1024)], b"%PDF-").is_some()
}

pub(super) fn extract(
    pdf: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages, .. } = options;
    if pages
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    if !detect(pdf) {
        return Err(ExtractError::InvalidPdf);
    }
    if nesting::too_deep(pdf) {
        return Err(ExtractError::TooLarge);
    }
    let document = PdfDocument::from_bytes(pdf.to_vec()).map_err(|error| open_error(&error))?;
    if document.is_encrypted()
        && (!matches!(document.authenticate(b""), Ok(true))
            || document
                .permissions()
                .is_some_and(|permissions| !permissions.copy))
    {
        return Err(ExtractError::Protected);
    }
    let total_pages = document.page_count().map_err(|error| open_error(&error))?;
    if let Some(range) = &pages
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }

    let pages = pages
        .unwrap_or(1..=total_pages)
        .into_par_iter()
        .map(|number| {
            let failed = |error: Error| match error {
                Error::EncryptedPdf => ExtractError::Protected,
                _ => ExtractError::PageFailed { page: number },
            };
            if document
                .get_page_content_data(number - 1)
                .is_ok_and(|content| nesting::too_deep(&content))
            {
                return Err(ExtractError::TooLarge);
            }
            let spans = page::spans(&document, number - 1).map_err(failed)?;
            let drawing = tables::drawing(&document, number - 1).map_err(failed)?;
            let bounds = document
                .get_page_media_box(number - 1)
                .ok()
                .map(|(_, bottom, _, top)| (bottom, top));
            Ok((number, lines::lines(spans), drawing, bounds))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let fonts = headings::Fonts::new(pages.iter().flat_map(|(_, lines, _, _)| lines));
    let pages = pages
        .into_par_iter()
        .map(|(number, lines, drawing, bounds)| {
            let tables = tables::detect(&lines, &drawing);
            let headings = headings::detect(&lines, &fonts, bounds);
            ExtractedPage {
                number,
                markdown: render::markdown(&blocks::blocks(&lines, &tables, &headings)),
            }
        })
        .collect();
    Ok(ExtractedDocument { total_pages, pages })
}

fn open_error(error: &Error) -> ExtractError {
    match error {
        Error::EncryptedPdf => ExtractError::Protected,
        _ => ExtractError::InvalidPdf,
    }
}
