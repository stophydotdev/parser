mod blocks;
mod headings;
mod lines;
mod metadata;
mod page;
mod tables;

use pdf_oxide::PdfDocument;
use rayon::prelude::*;

use super::Format;
use crate::{Document, Error, Options, Page, render};

pub(super) fn parse(pdf: &[u8], options: &Options) -> Result<Document, Error> {
    let document = PdfDocument::from_bytes(pdf.to_vec()).map_err(|error| open_error(&error))?;
    if document.is_encrypted()
        && (!matches!(document.authenticate(b""), Ok(true))
            || document
                .permissions()
                .is_some_and(|permissions| !permissions.copy))
    {
        return Err(Error::Protected);
    }
    let total_pages = document.page_count().map_err(|error| open_error(&error))?;
    if let Some(range) = &options.pages
        && *range.end() > total_pages
    {
        return Err(Error::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }

    let pages = options
        .pages
        .clone()
        .unwrap_or(1..=total_pages)
        .into_par_iter()
        .map(|number| {
            let failed = |error: pdf_oxide::Error| match error {
                pdf_oxide::Error::EncryptedPdf => Error::Protected,
                _ => Error::PageFailed { page: number },
            };
            let spans = page::spans(&document, number - 1).map_err(failed)?;
            let scanned = spans.is_empty() && metadata::covered_by_images(&document, number - 1);
            let drawing = tables::drawing(&document, number - 1).map_err(failed)?;
            let bounds = document
                .get_page_media_box(number - 1)
                .ok()
                .map(|(_, bottom, _, top)| (bottom, top));
            Ok((number, lines::lines(spans), drawing, bounds, scanned))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let fonts = headings::Fonts::new(pages.iter().flat_map(|(_, lines, ..)| lines));
    let pages = pages
        .into_par_iter()
        .map(|(number, lines, drawing, bounds, scanned)| {
            let tables = tables::detect(&lines, &drawing);
            let headings = headings::detect(&lines, &fonts, bounds);
            Page {
                number,
                content: render::markdown(&blocks::blocks(&lines, &tables, &headings)),
                needs_ocr: scanned,
            }
        })
        .collect();
    Ok(Document {
        title: metadata::title(&document),
        ..Document::new(Format::Pdf, total_pages, pages)
    })
}

fn open_error(error: &pdf_oxide::Error) -> Error {
    match error {
        pdf_oxide::Error::EncryptedPdf => Error::Protected,
        _ => Error::InvalidPdf,
    }
}
