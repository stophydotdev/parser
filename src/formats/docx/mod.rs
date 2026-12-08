mod body;
mod fields;
mod latex;
mod links;
mod math;
mod numbering;
mod pages;
mod styles;
mod xml;

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use self::body::{NoteSet, Notes, Part};
use self::numbering::{NumberFormat, Numbering};
use self::styles::Styles;
use self::xml::next;
use super::ooxml::{Kind, Package, Relationships, attr};
use crate::model::Block;
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Whether `bytes` is a ZIP package with a WordprocessingML main document.
pub(super) fn detect(bytes: &[u8]) -> bool {
    Package::open(bytes, Kind::Docx)
        .and_then(|mut package| package.main_part())
        .is_ok_and(|main| main.is_some())
}

pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages: range, .. } = options;
    if range
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    let mut package = Package::open(bytes, Kind::Docx)?;
    let main = package.main_part()?.ok_or(ExtractError::InvalidDocx)?;
    let relationships = package.relationships(&main)?;
    let styles = match read(&mut package, &relationships, "styles")? {
        Some(xml) => Styles::parse(&xml)?,
        None => Styles::default(),
    };
    let numbering = match read(&mut package, &relationships, "numbering")? {
        Some(xml) => Numbering::parse(&xml, &styles)?,
        None => Numbering::default(),
    };
    let (footnote_format, endnote_format) = match read(&mut package, &relationships, "settings")? {
        Some(xml) => note_formats(&xml)?,
        None => (NumberFormat::Decimal, NumberFormat::LowerRoman),
    };
    let notes = Notes {
        footnotes: NoteSet::new(
            notes(
                &mut package,
                &relationships,
                "footnotes",
                &styles,
                &numbering,
            )?,
            footnote_format,
        ),
        endnotes: NoteSet::new(
            notes(
                &mut package,
                &relationships,
                "endnotes",
                &styles,
                &numbering,
            )?,
            endnote_format,
        ),
    };
    let xml = package.text(&main)?.ok_or(ExtractError::InvalidDocx)?;
    let part = Part {
        styles: &styles,
        numbering: &numbering,
        relationships: &relationships,
    };
    let (mut pages, section) = body::document(&xml, part, notes)?;
    let headers = running(&mut package, &relationships, &section.headers, part)?;
    let footers = running(&mut package, &relationships, &section.footers, part)?;
    if let Some(first) = pages.first_mut() {
        first.splice(0..0, headers);
        first.extend(footers);
    }
    let total_pages = pages.len();
    if let Some(range) = &range
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }
    let range = range.unwrap_or(1..=total_pages);
    let pages = pages
        .into_iter()
        .zip(1..)
        .filter(|(_, number)| range.contains(number))
        .map(|(blocks, number)| ExtractedPage {
            number,
            markdown: render::markdown(&blocks),
        })
        .collect();
    Ok(ExtractedDocument { total_pages, pages })
}

fn read(
    package: &mut Package<'_>,
    relationships: &Relationships,
    kind: &str,
) -> Result<Option<String>, ExtractError> {
    match relationships.part(kind) {
        Some(name) => package.text(name),
        None => Ok(None),
    }
}

/// The paragraphs of the first page's header or footer, or of the other pages' when the
/// first page has none.
fn running(
    package: &mut Package<'_>,
    relationships: &Relationships,
    ids: &[Option<String>; 2],
    part: Part<'_>,
) -> Result<Vec<Block>, ExtractError> {
    for id in ids.iter().flatten() {
        let Some(name) = relationships.target(id) else {
            continue;
        };
        let Some(xml) = package.text(name)? else {
            continue;
        };
        let own = package.relationships(name)?;
        let blocks = body::running(
            &xml,
            Part {
                relationships: &own,
                ..part
            },
        )?;
        if !blocks.is_empty() {
            return Ok(blocks);
        }
    }
    Ok(Vec::new())
}

fn notes(
    package: &mut Package<'_>,
    relationships: &Relationships,
    kind: &str,
    styles: &Styles,
    numbering: &Numbering,
) -> Result<HashMap<String, String>, ExtractError> {
    let Some(name) = relationships.part(kind) else {
        return Ok(HashMap::new());
    };
    let Some(xml) = package.text(name)? else {
        return Ok(HashMap::new());
    };
    let relationships = package.relationships(name)?;
    let part = Part {
        styles,
        numbering,
        relationships: &relationships,
    };
    body::notes(&xml, part)
}

fn note_formats(xml: &str) -> Result<(NumberFormat, NumberFormat), ExtractError> {
    let mut formats = (NumberFormat::Decimal, NumberFormat::LowerRoman);
    let mut endnotes = None;
    let mut reader = Reader::from_str(xml);
    loop {
        match next(&mut reader)? {
            Event::Start(element) => match element.local_name().as_ref() {
                "footnotePr" => endnotes = Some(false),
                "endnotePr" => endnotes = Some(true),
                _ => {}
            },
            Event::Empty(element) if element.local_name().as_ref() == "numFmt" => {
                let format = NumberFormat::parse(&attr(&element, "val").unwrap_or_default());
                match endnotes {
                    Some(false) => formats.0 = format,
                    Some(true) => formats.1 = format,
                    None => {}
                }
            }
            Event::End(element)
                if matches!(element.local_name().as_ref(), "footnotePr" | "endnotePr") =>
            {
                endnotes = None;
            }
            Event::Eof => return Ok(formats),
            _ => {}
        }
    }
}
