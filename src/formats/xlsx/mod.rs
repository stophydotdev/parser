mod drawing;
mod numfmt;
mod sheet;
mod strings;
mod styles;
mod table;
mod workbook;
mod xml;

use std::collections::HashMap;

use sheet::{Context, Range};
use strings::SharedStrings;
use styles::Styles;
use xml::{Tag, walk};

use super::ooxml::{Kind, Package, Relationships, attr};
use crate::model::Block;
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Dense table cells a workbook may lay out, across all sheets.
const MAX_CELLS: usize = 4_000_000;
/// Cell text a workbook may hold, across all sheets.
const MAX_TEXT_BYTES: usize = 256 << 20;
const MAX_URL: usize = 2048;

/// Whether the bytes are a ZIP package whose content types declare a SpreadsheetML workbook.
pub(super) fn detect(bytes: &[u8]) -> bool {
    Package::open(bytes, Kind::Xlsx)
        .is_ok_and(|mut package| matches!(package.main_part(), Ok(Some(_))))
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
    let mut package = Package::open(bytes, Kind::Xlsx)?;
    let part = package.main_part()?.ok_or(ExtractError::InvalidWorkbook)?;
    let relationships = package.relationships(&part)?;
    let workbook = workbook::read(&mut package.xml(&part)?.ok_or(ExtractError::InvalidWorkbook)?)?;
    let mut budget = Budget {
        cells: MAX_CELLS,
        text: MAX_TEXT_BYTES,
    };
    let strings = match relationships
        .part("sharedStrings")
        .map(|path| package.xml(path))
        .transpose()?
        .flatten()
    {
        Some(mut xml) => strings::read(&mut xml, &mut budget)?,
        None => SharedStrings::default(),
    };
    let styles = match relationships
        .part("styles")
        .map(|path| package.xml(path))
        .transpose()?
        .flatten()
    {
        Some(mut xml) => styles::read(&mut xml)?,
        None => Styles::default(),
    };
    let worksheets: HashMap<&str, &str> = relationships
        .parts("worksheet")
        .chain(relationships.parts("chartsheet"))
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
            let invisible =
                !sheet.tables.is_empty() && sheet.cells.iter().any(|cell| cell.invisible);
            let own = if sheet.links.is_empty() && !sheet.drawn && !invisible {
                Relationships::default()
            } else {
                package.relationships(path)?
            };
            let links = links(&own, &sheet.links, &mut budget)?;
            let headers = if invisible {
                headers(&mut package, &own, &sheet.tables)?
            } else {
                Vec::new()
            };
            let mut blocks = table::blocks(sheet, &strings, &links, &headers, &mut budget)?;
            blocks.extend(drawing::blocks(&mut package, &own, &mut budget)?);
            if total_pages > 1 && !blocks.is_empty() {
                blocks.insert(
                    0,
                    Block::Heading {
                        level: 1,
                        text: name.to_owned(),
                    },
                );
            }
            Ok(ExtractedPage {
                number,
                markdown: render::markdown(&blocks),
            })
        })
        .collect::<Result<_, ExtractError>>()?;
    Ok(ExtractedDocument { total_pages, pages })
}

/// Resolves a sheet's hyperlinks to the URLs of their external relationships.
fn links(
    relationships: &Relationships,
    links: &[(u32, u32, String)],
    budget: &mut Budget,
) -> Result<table::Links, ExtractError> {
    let mut resolved = table::Links::new();
    for (row, column, id) in links {
        if let Some(url) = relationships.external(id).filter(|url| is_safe_url(url)) {
            budget.text(url.len())?;
            resolved.insert((*row, *column), url.to_owned());
        }
    }
    Ok(resolved)
}

/// The header rows of a sheet's tables.
fn headers(
    package: &mut Package<'_>,
    relationships: &Relationships,
    tables: &[String],
) -> Result<Vec<Range>, ExtractError> {
    let mut headers = Vec::new();
    for id in tables {
        let Some(target) = relationships.target(id).map(str::to_owned) else {
            continue;
        };
        let Some(mut xml) = package.xml(&target)? else {
            continue;
        };
        walk(&mut xml, |tag| {
            if let Tag::Open(element) = tag
                && element.local_name().as_ref() == "table"
                && attr(element, "headerRowCount").as_deref() != Some("0")
                && let Some(range) = attr(element, "ref").and_then(|text| sheet::range(&text))
            {
                headers.push(Range {
                    bottom: range.top,
                    ..range
                });
            }
        })?;
    }
    Ok(headers)
}

fn is_safe_url(url: &str) -> bool {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.trim().to_ascii_lowercase());
    !url.trim().is_empty()
        && url.len() <= MAX_URL
        && !matches!(scheme.as_deref(), Some("javascript" | "vbscript" | "data"))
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
