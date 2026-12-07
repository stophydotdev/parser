mod numfmt;
mod package;
mod sheet;
mod strings;
mod styles;
mod table;
mod workbook;

use std::collections::HashMap;

use package::Package;
use sheet::Context;
use strings::SharedStrings;
use styles::Styles;

use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Dense table cells a workbook may lay out, across all sheets.
const MAX_CELLS: usize = 4_000_000;
/// Cell text a workbook may hold, across all sheets.
const MAX_TEXT_BYTES: usize = 256 << 20;

/// Whether the bytes are a ZIP package whose content types declare a SpreadsheetML workbook.
pub(super) fn detect(bytes: &[u8]) -> bool {
    Package::open(bytes).is_some_and(|mut package| matches!(package.workbook(), Ok(Some(_))))
}

/// Converts each visible worksheet, in workbook order, to one page.
pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages, .. } = options;
    if pages
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    let mut package = Package::open(bytes).ok_or(ExtractError::InvalidWorkbook)?;
    let part = package.workbook()?.ok_or(ExtractError::InvalidWorkbook)?;
    let relationships = package.relationships(&part)?;
    let workbook = workbook::read(&mut package.xml(&part)?.ok_or(ExtractError::InvalidWorkbook)?)?;
    let target = |suffix: &str| {
        relationships
            .iter()
            .find(|relationship| relationship.kind.ends_with(suffix))
            .map(|relationship| relationship.target.clone())
    };
    let mut budget = Budget {
        cells: MAX_CELLS,
        text: MAX_TEXT_BYTES,
    };
    let strings = match target("/sharedStrings")
        .map(|path| package.xml(&path))
        .transpose()?
        .flatten()
    {
        Some(mut xml) => strings::read(&mut xml, &mut budget)?,
        None => SharedStrings::default(),
    };
    let styles = match target("/styles")
        .map(|path| package.xml(&path))
        .transpose()?
        .flatten()
    {
        Some(mut xml) => styles::read(&mut xml)?,
        None => Styles::default(),
    };
    let worksheets: HashMap<&str, &str> = relationships
        .iter()
        .filter(|relationship| relationship.kind.ends_with("/worksheet"))
        .map(|relationship| (relationship.id.as_str(), relationship.target.as_str()))
        .collect();
    let sheets: Vec<(&str, &str)> = workbook
        .sheets
        .iter()
        .filter(|sheet| sheet.visible)
        .filter_map(|sheet| {
            let target = worksheets.get(sheet.relationship.as_str())?;
            Some((sheet.name.as_str(), *target))
        })
        .collect();
    let total_pages = sheets.len();
    if let Some(range) = &pages
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }
    let context = Context {
        strings: &strings,
        styles: &styles,
        date1904: workbook.date1904,
    };
    let pages = pages
        .unwrap_or(1..=total_pages)
        .map(|number| {
            let (name, path) = sheets[number - 1];
            let sheet = match package.xml(path)? {
                Some(mut xml) => sheet::read(&mut xml, &context, &mut budget)?,
                None => sheet::Sheet::default(),
            };
            let blocks = table::blocks(name, sheet, &strings, &mut budget)?;
            Ok(ExtractedPage {
                number,
                markdown: render::markdown(&blocks),
            })
        })
        .collect::<Result<_, ExtractError>>()?;
    Ok(ExtractedDocument { total_pages, pages })
}

/// What remains of the workbook's cell and text allowance.
pub(super) struct Budget {
    cells: usize,
    text: usize,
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
