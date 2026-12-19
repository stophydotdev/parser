mod chart;
mod compose;
mod diagram;
mod numbering;
pub(super) mod order;
mod paragraph;
pub(super) mod slide;
mod template;
mod text;
mod title;
mod xml;

use std::collections::HashMap;

use rayon::prelude::*;

use self::compose::compose;
use self::paragraph::Paragraph;
use self::slide::{Content, Part, Rect};
use self::template::{Templates, load_templates};
use self::text::{own, text_blocks};
use self::xml::{Node, Xml, local, number, prefixed_attr};
use super::ooxml::{self, Kind, Package, Relationships};
use crate::model::Block;
use crate::render;
use crate::{Document, Page, ParseError, ParseOptions};

/// Whether the bytes are a PowerPoint package (`.pptx`, `.pptm`, `.ppsx`, or a template).
pub(super) fn is_presentation(bytes: &[u8]) -> bool {
    ooxml::detect(bytes, Kind::Pptx)
}

/// The number of slides, read from the presentation part alone.
pub(super) fn page_count(bytes: &[u8]) -> Result<usize, ParseError> {
    let (_, _, (ids, ..)) = open(bytes)?;
    Ok(ids.len())
}

/// The package, the name of its presentation part, and what [`presentation`] reads from it.
fn open(bytes: &[u8]) -> Result<(Package<'_>, String, Presentation), ParseError> {
    let mut package = Package::open(bytes, Kind::Pptx)?;
    let main = package
        .main_part()?
        .ok_or(ParseError::InvalidPresentation)?;
    let text = package
        .text(&main)?
        .ok_or(ParseError::InvalidPresentation)?;
    let presentation = presentation(&text).ok_or(ParseError::InvalidPresentation)?;
    Ok((package, main, presentation))
}

pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages, stop, .. } = options;
    let (mut package, main, (ids, masters, size)) = open(bytes)?;
    let relationships = package.relationships(&main)?;
    let slides: Vec<Option<&str>> = ids.iter().map(|id| relationships.target(id)).collect();
    let sole_master: Vec<String> = match masters.as_slice() {
        [id] => relationships
            .target(id)
            .map(String::from)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    let total_pages = slides.len();
    let pages = super::wanted(pages, total_pages)?;

    let (loaded, masters) = rayon::join(
        || {
            pages
                .into_par_iter()
                .map_init(
                    || package.clone(),
                    |package, number| {
                        crate::stop::check(stop.as_ref())?;
                        let name =
                            slides[number - 1].ok_or(ParseError::PageFailed { page: number })?;
                        load(package, name, number)
                    },
                )
                .collect::<Vec<_>>()
                .into_iter()
                .collect::<Result<Vec<_>, _>>()
        },
        || load_templates(&package, sole_master, false),
    );
    let loaded = loaded?;
    let mut templates: Templates = masters?.into_iter().collect();
    let mut layouts: Vec<String> = loaded
        .iter()
        .flatten()
        .filter_map(|slide| slide.layout.clone())
        .collect();
    layouts.sort_unstable();
    layouts.dedup();
    templates.extend(load_templates(&package, layouts, true)?);
    let mut missing: Vec<String> = templates
        .values()
        .filter_map(|template| template.master.clone())
        .filter(|master| !templates.contains_key(master))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    templates.extend(load_templates(&package, missing, false)?);
    template::check_budget(loaded.iter().flatten(), &templates)?;
    let pages = loaded
        .into_par_iter()
        .flatten()
        .map(|slide| {
            Ok(Page::new(
                slide.number,
                render::markdown(&compose(&slide, template::layers(&slide, &templates), size))?,
            ))
        })
        .collect::<Result<_, ParseError>>()?;
    Ok(Document::new(total_pages, pages))
}

/// The slide relationship IDs in presentation order, the master relationship IDs, and the
/// slide size.
type Presentation = (Vec<String>, Vec<String>, Rect);

fn presentation(text: &str) -> Option<Presentation> {
    let mut xml = Xml::new(text);
    let mut ids = Vec::new();
    let mut masters = Vec::new();
    let mut size = Rect::default();
    loop {
        match xml.next().ok()? {
            Node::Open(element) if matches!(local(&element), "defaultTextStyle" | "extLst") => {
                xml.skip(&element).ok()?;
            }
            Node::Open(element) | Node::Leaf(element) => match local(&element) {
                "sldId" => ids.extend(prefixed_attr(&element, "id").map(String::from)),
                "sldMasterId" => masters.extend(prefixed_attr(&element, "id").map(String::from)),
                "sldSz" => {
                    size.width = number(&element, "cx").unwrap_or(0) as f64;
                    size.height = number(&element, "cy").unwrap_or(0) as f64;
                }
                _ => {}
            },
            Node::Eof => return Some((ids, masters, size)),
            _ => {}
        }
    }
}

/// Reads a part, treating one that cannot be read as missing so a damaged part does not fail the deck.
fn read(package: &mut Package, name: &str) -> Result<Option<String>, ParseError> {
    match package.text(name) {
        Err(ParseError::InvalidPresentation) => Ok(None),
        result => result,
    }
}

/// Parses a slide-like part, treating one that cannot be read or parsed as missing.
fn parse(package: &mut Package, name: &str) -> Result<Option<Part>, ParseError> {
    match read(package, name)?
        .map(|text| slide::parse(&text))
        .transpose()
    {
        Err(ParseError::InvalidPresentation) => Ok(None),
        part => part,
    }
}

/// A visible slide with everything it references, ready to compose.
struct Loaded {
    number: usize,
    part: Part,
    layout: Option<String>,
    /// The slide's relationships, for its hyperlinks.
    links: Relationships,
    /// Blocks for charts and diagrams, by relationship ID.
    graphics: HashMap<String, Vec<Block>>,
    notes: Vec<Block>,
}

fn load(package: &mut Package, name: &str, number: usize) -> Result<Option<Loaded>, ParseError> {
    let part = parse(package, name)?.ok_or(ParseError::PageFailed { page: number })?;
    if part.hidden {
        return Ok(None);
    }
    let relationships = package.relationships(name)?;
    let layout = relationships.part("slideLayout").map(str::to_owned);
    let notes = match relationships.part("notesSlide") {
        Some(notes) => notes_blocks(package, notes)?,
        None => Vec::new(),
    };
    let mut graphics = HashMap::new();
    for shape in &part.shapes {
        let (Content::Chart(id) | Content::Diagram(id)) = &shape.content else {
            continue;
        };
        let Some(text) = relationships
            .target(id)
            .map(|target| read(package, target))
            .transpose()?
            .flatten()
        else {
            continue;
        };
        let blocks = match &shape.content {
            Content::Chart(_) => chart::blocks(&text),
            _ => diagram::blocks(&text),
        };
        if let Ok(blocks) = blocks {
            graphics.insert(id.clone(), blocks);
        }
    }
    Ok(Some(Loaded {
        number,
        part,
        layout,
        links: relationships,
        graphics,
        notes,
    }))
}

fn notes_blocks(package: &mut Package, name: &str) -> Result<Vec<Block>, ParseError> {
    let Some(part) = parse(package, name)? else {
        return Ok(Vec::new());
    };
    let bodies: Vec<&[Paragraph]> = part
        .shapes
        .iter()
        .filter_map(|shape| match (&shape.placeholder, &shape.content) {
            (Some(placeholder), Content::Text(paragraphs)) if placeholder.kind == "body" => {
                Some(paragraphs.as_slice())
            }
            _ => None,
        })
        .collect();
    let linked = bodies
        .iter()
        .flat_map(|paragraphs| paragraphs.iter().flat_map(|paragraph| &paragraph.runs))
        .any(|run| run.style.link.is_some());
    let links = if linked {
        package.relationships(name)?
    } else {
        Relationships::default()
    };
    let mut blocks = Vec::new();
    for paragraphs in bodies {
        text_blocks(paragraphs, own, &links, &mut blocks);
    }
    if blocks.is_empty() {
        return Ok(blocks);
    }
    blocks.insert(0, Block::Paragraph("Speaker notes:".to_owned()));
    Ok(vec![Block::Quote(blocks)])
}
