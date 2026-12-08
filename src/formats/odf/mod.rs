mod flow;
mod package;
mod sheet;
mod slides;
mod styles;
mod text;
mod xml;

use std::ops::RangeInclusive;

use package::Document;
use styles::Styles;

use super::Format;
use crate::model::Block;
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

pub(in crate::formats) use package::detect;

/// Table cells a document may lay out, across all tables and sheets.
const MAX_CELLS: usize = 4_000_000;
/// Text a document may hold, across all pages.
const MAX_TEXT_BYTES: usize = 256 << 20;

/// Converts an OpenDocument text, spreadsheet or presentation: a text document splits into
/// pages at its explicit page breaks, a spreadsheet gives one page per visible sheet, and a
/// presentation one page per visible slide.
pub(super) fn extract(
    bytes: &[u8],
    format: Format,
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages: range, .. } = options;
    if range
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    let mut document = Document::open(bytes).ok_or(ExtractError::InvalidOpenDocument)?;
    let mut styles = Styles::default();
    let wanted = Pages(range.clone());
    let Paged { total, pages } = match format {
        Format::Ods => sheet::read(&mut document, &mut styles, wanted)?,
        Format::Odp => slides::read(&mut document, &mut styles, wanted)?,
        _ => text::read(&mut document, &mut styles)?,
    };
    if let Some(range) = &range
        && *range.end() > total
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages: total,
        });
    }
    let pages = pages
        .into_iter()
        .filter(|(number, _)| range.as_ref().is_none_or(|range| range.contains(number)))
        .map(|(number, blocks)| ExtractedPage {
            number,
            markdown: render::markdown(&blocks),
        })
        .collect();
    Ok(ExtractedDocument {
        total_pages: total,
        pages,
    })
}

/// The pages a document has, and the blocks of those it converted, by page number.
struct Paged {
    total: usize,
    pages: Vec<(usize, Vec<Block>)>,
}

/// The pages the caller asked for, so sheets and slides outside them are skipped unread.
struct Pages(Option<RangeInclusive<usize>>);

impl Pages {
    fn contains(&self, number: usize) -> bool {
        self.0.as_ref().is_none_or(|range| range.contains(&number))
    }
}

/// What remains of a document's cell and text allowance.
pub(super) struct Budget {
    cells: usize,
    text: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            cells: MAX_CELLS,
            text: MAX_TEXT_BYTES,
        }
    }
}

impl Budget {
    pub(super) fn cells(&mut self, count: usize) -> Result<(), ExtractError> {
        self.cells = self
            .cells
            .checked_sub(count)
            .ok_or(ExtractError::TooLarge)?;
        Ok(())
    }

    pub(super) fn text(&mut self, bytes: usize) -> Result<(), ExtractError> {
        self.text = self.text.checked_sub(bytes).ok_or(ExtractError::TooLarge)?;
        Ok(())
    }
}
