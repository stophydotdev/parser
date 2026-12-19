mod flow;
pub(super) mod package;
mod sheet;
mod slides;
mod styles;
mod xml;

use std::ops::RangeInclusive;

use flow::{Flow, charts};
use package::OdfFile;
use styles::Styles;

use super::Format;
use super::xlsx::{Budget, MAX_CELLS, MAX_TEXT_BYTES};
use crate::model::Block;
use crate::{Document, Page, ParseError, ParseOptions, Stop, render};

pub(in crate::formats) use package::detect;

/// Converts an OpenDocument text, spreadsheet or presentation: a text document splits into
/// pages at its explicit page breaks, a spreadsheet gives one page per visible sheet, and a
/// presentation one page per visible slide.
pub(super) fn extract(
    bytes: &[u8],
    format: Format,
    options: ParseOptions,
) -> Result<Document, ParseError> {
    let ParseOptions {
        pages: range, stop, ..
    } = options;
    let stop = stop.as_ref();
    let mut document = OdfFile::open(bytes).ok_or(ParseError::InvalidOpenDocument)?;
    let mut styles = Styles::default();
    let wanted = Pages(range.clone());
    let Paged { total, pages } = match format {
        Format::Ods => sheet::read(&mut document, &mut styles, wanted, stop)?,
        Format::Odp => slides::read(&mut document, &mut styles, wanted, stop)?,
        _ => text(&mut document, &mut styles, stop)?,
    };
    let range = super::wanted(range, total)?;
    let pages = pages
        .into_iter()
        .filter(|(number, _)| range.contains(number))
        .map(|(number, blocks)| Ok(Page::new(number, render::markdown(&blocks)?)))
        .collect::<Result<_, ParseError>>()?;
    Ok(Document::new(total, pages))
}

/// Converts a text document, splitting pages at explicit page breaks only.
fn text(
    document: &mut OdfFile<'_>,
    styles: &mut Styles,
    stop: Option<&Stop>,
) -> Result<Paged, ParseError> {
    let mut flow = Flow::new(true);
    flow.charts = charts(document, stop)?;
    document.read(styles, &mut flow, stop)?;
    let mut pages: Vec<_> = (1..).zip(flow.finish()).collect();
    if pages.is_empty() {
        pages.push((1, Vec::new()));
    }
    Ok(Paged {
        total: pages.len(),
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

/// The cells and text one document, or one embedded chart, may lay out.
fn budget() -> Budget {
    Budget::new(MAX_CELLS, MAX_TEXT_BYTES)
}
