mod budget;
mod drawing;
mod numfmt;
mod sheet;
mod strings;
mod styles;
pub(super) mod table;
mod workbook;
mod xml;

use std::collections::HashMap;
use std::ops::RangeInclusive;

use rayon::prelude::*;

pub(super) use budget::Budget;
use sheet::{Context, Range};
use strings::SharedStrings;
use styles::Styles;
use xml::{Tag, walk};

use super::ooxml::{self, Kind, Package, Relationships, attr};
use crate::model::Block;
use crate::{Document, Page, ParseError, ParseOptions, render};

/// Dense table cells a workbook may lay out, across all sheets.
pub(super) const MAX_CELLS: usize = 4_000_000;
/// Cell text a workbook may hold, across all sheets.
pub(super) const MAX_TEXT_BYTES: usize = 256 << 20;
const MAX_URL: usize = 2048;
const PARALLEL_BYTES: u64 = 128 << 10;

/// Whether the bytes are a ZIP package whose content types declare a SpreadsheetML workbook.
pub(super) fn detect(bytes: &[u8]) -> bool {
    ooxml::detect(bytes, Kind::Xlsx)
}

/// Converts each visible worksheet, in workbook order, to one page.
pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages, stop, .. } = options;
    let mut package = Package::open(bytes, Kind::Xlsx)?;
    let part = package.main_part()?.ok_or(ParseError::InvalidWorkbook)?;
    let relationships = package.relationships(&part)?;
    let workbook = workbook::read(&mut package.xml(&part)?.ok_or(ParseError::InvalidWorkbook)?)?;
    let mut budget = Budget::new(MAX_CELLS, MAX_TEXT_BYTES);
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
    let sheets = visible_sheets(&workbook, &relationships);
    let total_pages = sheets.len();
    let pages = super::wanted(pages, total_pages)?;
    let context = Context {
        strings: &strings,
        styles: &styles,
        date1904: workbook.date1904,
        stop: stop.as_ref(),
    };
    let convert = |package: &mut Package<'_>, budget: &mut Budget, number: usize| {
        crate::stop::check(context.stop)?;
        let (name, path) = sheets[number - 1];
        let sheet = match package.xml(path)? {
            Some(mut xml) => sheet::read(&mut xml, &context, budget)?,
            None => sheet::Sheet::default(),
        };
        let invisible =
            !sheet.tables.is_empty() && sheet.cells.iter().any(|cell| cell.look.invisible);
        let own = if sheet.links.is_empty() && !sheet.drawn && !invisible {
            Relationships::default()
        } else {
            package.relationships(path)?
        };
        let links = links(&own, &sheet.links, budget)?;
        let headers = if invisible {
            headers(package, &own, &sheet.tables)?
        } else {
            Vec::new()
        };
        let mut blocks = table::blocks(sheet, &strings, &links, &headers, budget)?;
        blocks.extend(drawing::blocks(package, &own, budget)?);
        if total_pages > 1 && !blocks.is_empty() {
            blocks.insert(
                0,
                Block::Heading {
                    level: 1,
                    text: name.to_owned(),
                },
            );
        }
        Ok(Page::new(number, render::markdown(&blocks)?))
    };
    let parallel = worth_threads(&package, pages.clone().map(|number| sheets[number - 1].1))
        .then(|| in_parallel(&package, &budget, &pages, &convert))
        .flatten();
    let pages = match parallel {
        Some(pages) => pages,
        None => pages
            .map(|number| convert(&mut package, &mut budget, number))
            .collect::<Result<_, ParseError>>()?,
    };
    Ok(Document::new(total_pages, pages))
}

/// The number of visible sheets, read from the workbook part alone.
pub(super) fn page_count(bytes: &[u8]) -> Result<usize, ParseError> {
    let mut package = Package::open(bytes, Kind::Xlsx)?;
    let part = package.main_part()?.ok_or(ParseError::InvalidWorkbook)?;
    let relationships = package.relationships(&part)?;
    let workbook = workbook::read(&mut package.xml(&part)?.ok_or(ParseError::InvalidWorkbook)?)?;
    Ok(visible_sheets(&workbook, &relationships).len())
}

/// The name and part of each visible sheet, in workbook order.
fn visible_sheets<'w>(
    workbook: &'w workbook::Workbook,
    relationships: &'w Relationships,
) -> Vec<(&'w str, &'w str)> {
    let worksheets: HashMap<&str, &str> = relationships
        .parts("worksheet")
        .chain(relationships.parts("chartsheet"))
        .map(|relationship| (relationship.id.as_str(), relationship.target.as_str()))
        .collect();
    workbook
        .sheets
        .iter()
        .filter(|sheet| sheet.visible)
        .filter_map(|sheet| {
            let target = worksheets.get(sheet.relationship.as_str())?;
            Some((sheet.name.as_str(), *target))
        })
        .collect()
}

/// Whether the wanted sheets other than the largest declare enough XML that converting them on
/// other threads, beside the largest, saves more time than waking the threads costs.
fn worth_threads<'p>(package: &Package<'_>, paths: impl Iterator<Item = &'p str>) -> bool {
    let (total, largest) = paths.fold((0_u64, 0_u64), |(total, largest), path| {
        let size = package.declared_size(path).unwrap_or(0);
        (total.saturating_add(size), largest.max(size))
    });
    total - largest >= PARALLEL_BYTES
}

/// Converts the wanted sheets on several threads, or returns `None` when converting them in
/// order might end differently: a sheet failed, or the package's reads fit its budget in the order
/// they ran but might not in sheet order. The caller then converts them in order, so pages and
/// errors never depend on how threads ran.
fn in_parallel<'a>(
    package: &Package<'a>,
    budget: &Budget,
    pages: &RangeInclusive<usize>,
    convert: &(impl Fn(&mut Package<'a>, &mut Budget, usize) -> Result<Page, ParseError> + Sync),
) -> Option<Vec<Page>> {
    let package = package.fork();
    let pool = budget.pool();
    let pages = (*pages.start()..*pages.end() + 1)
        .into_par_iter()
        .map_init(
            || package.clone(),
            |package, number| convert(package, &mut Budget::leasing(&pool), number),
        )
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    package.fits_in_any_order().then_some(pages)
}

/// Resolves a sheet's hyperlinks to the URLs of their external relationships.
fn links(
    relationships: &Relationships,
    links: &[(u32, u32, String)],
    budget: &mut Budget,
) -> Result<table::Links, ParseError> {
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
) -> Result<Vec<Range>, ParseError> {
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
