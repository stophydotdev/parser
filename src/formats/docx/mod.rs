mod body;
mod fields;
mod latex;
mod links;
mod math;
pub(super) mod numbering;
mod pages;
mod styles;
mod xml;

use std::collections::{HashMap, HashSet};

use quick_xml::Reader;
use quick_xml::events::Event;

use self::body::{NoteSet, Notes, Part};
use self::numbering::{NumberFormat, Numbering};
use self::styles::Styles;
use self::xml::next;
use super::ooxml::{self, Kind, Package, Relationships, attr};
use crate::model::Block;
use crate::{Document, Page, ParseError, ParseOptions, Stop, render};

/// Whether `bytes` is a ZIP package with a WordprocessingML main document.
pub(super) fn detect(bytes: &[u8]) -> bool {
    ooxml::detect(bytes, Kind::Docx)
}

pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions {
        pages: range, stop, ..
    } = options;
    let stop = stop.as_ref();
    let mut package = Package::open(bytes, Kind::Docx)?;
    let main = package.main_part()?.ok_or(ParseError::InvalidDocx)?;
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
                stop,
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
                stop,
            )?,
            endnote_format,
        ),
    };
    let xml = package.text(&main)?.ok_or(ParseError::InvalidDocx)?;
    let part = Part {
        styles: &styles,
        numbering: &numbering,
        relationships: &relationships,
        stop,
    };
    let mut document = body::document(&xml, part, notes)?;
    let mut used_headers = HashSet::new();
    let mut used_footers = HashSet::new();
    for (section, page) in document.pagination.starts {
        let section = &document.sections[section];
        let page = &mut document.pagination.pages[page];
        let headers = running(
            &mut package,
            &relationships,
            &section.headers,
            part,
            &mut used_headers,
        )?;
        let footers = running(
            &mut package,
            &relationships,
            &section.footers,
            part,
            &mut used_footers,
        )?;
        page.splice(0..0, headers);
        page.extend(footers);
    }
    let pages = document.pagination.pages;
    let total_pages = pages.len();
    let range = super::wanted(range, total_pages)?;
    let pages = pages
        .into_iter()
        .zip(1..)
        .filter(|(_, number)| range.contains(number))
        .map(|(blocks, number)| Ok(Page::new(number, render::markdown(&blocks)?)))
        .collect::<Result<_, ParseError>>()?;
    Ok(Document::new(total_pages, pages))
}

fn read(
    package: &mut Package<'_>,
    relationships: &Relationships,
    kind: &str,
) -> Result<Option<String>, ParseError> {
    match relationships.part(kind) {
        Some(name) => package.text(name),
        None => Ok(None),
    }
}

/// The first available header or footer in a section, emitted where its part first appears.
fn running<'a>(
    package: &mut Package<'_>,
    relationships: &'a Relationships,
    ids: &[Option<String>; 2],
    part: Part<'_>,
    seen: &mut HashSet<&'a str>,
) -> Result<Vec<Block>, ParseError> {
    for id in ids.iter().flatten() {
        let Some(name) = relationships.target(id) else {
            continue;
        };
        if seen.contains(name) {
            return Ok(Vec::new());
        }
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
            seen.insert(name);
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
    stop: Option<&Stop>,
) -> Result<HashMap<String, String>, ParseError> {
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
        stop,
    };
    body::notes(&xml, part)
}

fn note_formats(xml: &str) -> Result<(NumberFormat, NumberFormat), ParseError> {
    let (mut footnotes, mut endnotes) = (NumberFormat::Decimal, NumberFormat::LowerRoman);
    let mut current = None;
    let mut reader = Reader::from_str(xml);
    loop {
        match next(&mut reader)? {
            Event::Start(element) => match element.local_name().as_ref() {
                "footnotePr" => current = Some(&mut footnotes),
                "endnotePr" => current = Some(&mut endnotes),
                _ => {}
            },
            Event::Empty(element) if element.local_name().as_ref() == "numFmt" => {
                if let Some(format) = &mut current {
                    **format = NumberFormat::parse(&attr(&element, "val").unwrap_or_default());
                }
            }
            Event::End(element)
                if matches!(element.local_name().as_ref(), "footnotePr" | "endnotePr") =>
            {
                current = None;
            }
            Event::Eof => return Ok((footnotes, endnotes)),
            _ => {}
        }
    }
}
