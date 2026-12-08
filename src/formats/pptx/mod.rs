mod chart;
mod diagram;
mod numbering;
pub(super) mod order;
pub(super) mod slide;
mod text;
mod title;
mod xml;

use std::collections::HashMap;

use rayon::prelude::*;

use self::slide::{Content, Level, Paragraph, Part, Placeholder, Rect, Shape};
use self::text::{cell_text, escape, heading, own, text_blocks};
use self::title::{fallback_title, title_span};
use self::xml::{Node, Xml, local, number, prefixed_attr};
use super::ooxml::{Kind, Package, Relationships};
use crate::model::Block;
use crate::render;
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage};

/// Whether the bytes are a PowerPoint package (`.pptx`, `.pptm`, `.ppsx`, or a template).
pub(super) fn is_presentation(bytes: &[u8]) -> bool {
    Package::open(bytes, Kind::Pptx)
        .is_ok_and(|mut package| matches!(package.main_part(), Ok(Some(_))))
}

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
    let mut package = Package::open(bytes, Kind::Pptx)?;
    let main = package
        .main_part()?
        .ok_or(ExtractError::InvalidPresentation)?;
    let text = package
        .text(&main)?
        .ok_or(ExtractError::InvalidPresentation)?;
    let (ids, masters, size) = presentation(&text).ok_or(ExtractError::InvalidPresentation)?;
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
    if let Some(range) = &pages
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }

    let (loaded, masters) = rayon::join(
        || {
            pages
                .unwrap_or(1..=total_pages)
                .into_par_iter()
                .map_init(
                    || package.clone(),
                    |package, number| {
                        let name =
                            slides[number - 1].ok_or(ExtractError::PageFailed { page: number })?;
                        load(package, name, number)
                    },
                )
                .collect::<Result<Vec<_>, _>>()
        },
        || load_templates(&package, sole_master, false),
    );
    let loaded = loaded?;
    let mut templates: HashMap<String, Template> = masters?.into_iter().collect();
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
    let pages = loaded
        .into_par_iter()
        .flatten()
        .map(|slide| ExtractedPage {
            number: slide.number,
            markdown: render::markdown(&compose(&slide, &templates, size)),
        })
        .collect();
    Ok(ExtractedDocument { total_pages, pages })
}

/// The slide relationship IDs in presentation order, the master relationship
/// IDs, and the slide size.
fn presentation(text: &str) -> Option<(Vec<String>, Vec<String>, Rect)> {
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
fn read(package: &mut Package, name: &str) -> Result<Option<String>, ExtractError> {
    match package.text(name) {
        Err(ExtractError::InvalidPresentation) => Ok(None),
        result => result,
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

fn load(package: &mut Package, name: &str, number: usize) -> Result<Option<Loaded>, ExtractError> {
    let failed = || ExtractError::PageFailed { page: number };
    let text = read(package, name)?.ok_or_else(failed)?;
    let part = slide::parse(&text).map_err(|error| match error {
        slide::Error::TooManyShapes => ExtractError::TooLarge,
        slide::Error::Malformed => failed(),
    })?;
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

fn notes_blocks(package: &mut Package, name: &str) -> Result<Vec<Block>, ExtractError> {
    let Some(text) = read(package, name)? else {
        return Ok(Vec::new());
    };
    let part = match slide::parse(&text) {
        Ok(part) => part,
        Err(slide::Error::TooManyShapes) => return Err(ExtractError::TooLarge),
        Err(slide::Error::Malformed) => return Ok(Vec::new()),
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

/// A parsed layout or master, and the master a layout inherits from.
struct Template {
    part: Part,
    master: Option<String>,
}

/// Parses layouts, or masters, in parallel.
fn load_templates(
    package: &Package,
    names: Vec<String>,
    layouts: bool,
) -> Result<Vec<(String, Template)>, ExtractError> {
    names
        .into_par_iter()
        .map_init(
            || package.clone(),
            |package, name| Ok((name.clone(), template(package, &name, layouts)?)),
        )
        .collect()
}

fn template(package: &mut Package, name: &str, layout: bool) -> Result<Template, ExtractError> {
    let part = match read(package, name)?.map(|text| slide::parse(&text)) {
        Some(Ok(part)) => part,
        Some(Err(slide::Error::TooManyShapes)) => return Err(ExtractError::TooLarge),
        Some(Err(slide::Error::Malformed)) | None => Part::default(),
    };
    let master = if layout {
        package
            .relationships(name)?
            .part("slideMaster")
            .map(str::to_owned)
    } else {
        None
    };
    Ok(Template { part, master })
}

/// What a slide placeholder inherits from its layout and master.
struct Inherited<'p> {
    layout: Option<&'p Shape>,
    master: Option<&'p Shape>,
    styles: Option<&'p slide::Levels>,
}

fn compose(slide: &Loaded, templates: &HashMap<String, Template>, size: Rect) -> Vec<Block> {
    let layout = slide.layout.as_ref().and_then(|name| templates.get(name));
    let master = layout
        .and_then(|layout| layout.master.as_ref())
        .and_then(|name| templates.get(name));
    let inherit = |placeholder: &Placeholder| {
        let from_layout = layout.and_then(|layout| matching(&layout.part, placeholder, true));
        let key = from_layout
            .and_then(|shape| shape.placeholder.as_ref())
            .unwrap_or(placeholder);
        Inherited {
            layout: from_layout,
            master: master.and_then(|master| matching(&master.part, key, false)),
            styles: master.map(|master| &master.part.styles[style(&placeholder.kind)]),
        }
    };

    let shapes = &slide.part.shapes;
    let titled = shapes.iter().any(|shape| {
        shape.placeholder.as_ref().is_some_and(|placeholder| category(&placeholder.kind) == "title")
            && matches!(&shape.content, Content::Text(paragraphs) if !slide::join(paragraphs).is_empty())
    });
    let inherited: Vec<Option<Inherited>> = shapes
        .iter()
        .map(|shape| shape.placeholder.as_ref().map(inherit))
        .collect();
    let rects: Vec<Option<Rect>> = shapes
        .iter()
        .zip(&inherited)
        .map(|(shape, inherited)| {
            shape
                .rect
                .or_else(|| inherited.as_ref()?.layout?.rect)
                .or_else(|| inherited.as_ref()?.master?.rect)
        })
        .collect();
    let fallback = if titled {
        None
    } else {
        fallback_title(shapes, &rects, size, |index, paragraph| {
            resolve(&shapes[index], inherited[index].as_ref(), paragraph)
        })
    };
    let mut titles = Vec::new();
    let mut footers = Vec::new();
    let mut groups: [Vec<(Rect, Vec<Block>)>; 3] = Default::default();
    for (index, shape) in shapes.iter().enumerate() {
        let mut from = 0;
        if let Some((title, count)) = fallback
            && title == index
            && let Content::Text(paragraphs) = &shape.content
        {
            titles.push(Block::Heading {
                level: 1,
                text: heading(&paragraphs[..count], &slide.links),
            });
            from = count;
        }
        let inherited = inherited[index].as_ref();
        let rect = rects[index];
        if rect.is_some_and(|rect| off_slide(rect, size)) {
            continue;
        }
        let rect = rect.unwrap_or_default();
        let kind = shape
            .placeholder
            .as_ref()
            .map(|placeholder| placeholder.kind.as_str());
        match (kind, &shape.content) {
            (Some("ftr"), Content::Text(paragraphs)) => {
                text_blocks(paragraphs, own, &slide.links, &mut footers);
            }
            (Some("dt" | "ftr" | "sldNum" | "hdr" | "sldImg"), _) => {}
            (Some("title" | "ctrTitle"), Content::Text(paragraphs)) => {
                let (title, rest) = paragraphs.split_at(title_span(paragraphs));
                let text = heading(title, &slide.links);
                if !text.is_empty() {
                    titles.push(Block::Heading { level: 1, text });
                }
                text_blocks(rest, own, &slide.links, &mut titles);
            }
            (kind, content) => {
                let mut blocks = Vec::new();
                content_blocks(shape, content, from, inherited, slide, &mut blocks);
                if !blocks.is_empty() {
                    let group = match kind {
                        Some("subTitle") => 0,
                        Some(_) => 1,
                        None => 2,
                    };
                    groups[group].push((rect, blocks));
                }
            }
        }
    }
    let mut blocks = titles;
    for group in groups {
        let group = headed(group);
        let rects: Vec<Rect> = group.iter().map(|(rect, _)| *rect).collect();
        let mut group: Vec<Option<Vec<Block>>> =
            group.into_iter().map(|(_, blocks)| Some(blocks)).collect();
        for index in order::reading_order(&rects) {
            blocks.extend(group[index].take().into_iter().flatten());
        }
    }
    blocks.extend(footers);
    blocks.extend(slide.notes.iter().cloned());
    blocks
}

/// Shapes with each short label joined to the list or longer text it heads.
fn headed(group: Vec<(Rect, Vec<Block>)>) -> Vec<(Rect, Vec<Block>)> {
    let rects: Vec<Rect> = group.iter().map(|(rect, _)| *rect).collect();
    let labels: Vec<bool> = group
        .iter()
        .map(|(_, blocks)| {
            matches!(blocks.as_slice(), [Block::Paragraph(text)]
                if !text.contains('\n') && text.chars().count() <= 80)
        })
        .collect();
    let bodies: Vec<bool> = group
        .iter()
        .map(|(_, blocks)| {
            blocks.len() > 1 || matches!(blocks.as_slice(), [Block::List(_) | Block::Table(_)])
        })
        .collect();
    let mut group: Vec<Option<(Rect, Vec<Block>)>> = group.into_iter().map(Some).collect();
    for (label, body) in order::heads(&rects, &labels, &bodies) {
        if let (Some((head, mut joined)), Some((rect, rest))) =
            (group[label].take(), group[body].take())
        {
            joined.extend(rest);
            group[label] = Some((order::union(head, rect), joined));
        }
    }
    group.into_iter().flatten().collect()
}

fn content_blocks(
    shape: &Shape,
    content: &Content,
    from: usize,
    inherited: Option<&Inherited>,
    slide: &Loaded,
    blocks: &mut Vec<Block>,
) {
    match content {
        Content::Text(paragraphs) => {
            let resolve = |paragraph: &Paragraph| resolve(shape, inherited, paragraph);
            text_blocks(&paragraphs[from..], resolve, &slide.links, blocks);
        }
        Content::Table(rows) => {
            let rows: Vec<Vec<String>> = rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| cell_text(cell, &slide.links))
                        .collect()
                })
                .collect();
            let rows = compact(&rows);
            if !rows.is_empty() {
                blocks.push(Block::Table(rows));
            }
        }
        Content::Image(alt) => {
            if !alt.is_empty() {
                blocks.push(Block::Paragraph(escape(alt)));
            }
        }
        Content::Chart(id) | Content::Diagram(id) => {
            blocks.extend(slide.graphics.get(id).into_iter().flatten().cloned());
        }
        Content::None => {}
    }
}

/// What a paragraph sets or inherits from its shape's list style and, for a
/// placeholder, its layout, master, and master text style.
fn resolve(shape: &Shape, inherited: Option<&Inherited>, paragraph: &Paragraph) -> Level {
    let index = usize::from(paragraph.level);
    let mut level = own(paragraph).or(shape.levels[index]);
    if let Some(inherited) = inherited {
        let layout = inherited.layout.map(|shape| &shape.levels);
        let master = inherited.master.map(|shape| &shape.levels);
        for levels in [layout, master, inherited.styles].into_iter().flatten() {
            level = level.or(levels[index]);
        }
    }
    level
}

/// A table without the rows and columns that hold no text, such as the
/// columns that merged cells cover.
fn compact(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let used: Vec<bool> = (0..columns)
        .map(|column| {
            rows.iter()
                .any(|row| row.get(column).is_some_and(|cell| !cell.is_empty()))
        })
        .collect();
    rows.iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .map(|row| {
            row.iter()
                .zip(&used)
                .filter(|(_, used)| **used)
                .map(|(cell, _)| cell.clone())
                .collect()
        })
        .collect()
}

/// The layout or master placeholder a placeholder inherits from: by index
/// when asked and available, otherwise by type.
fn matching<'p>(part: &'p Part, placeholder: &Placeholder, by_index: bool) -> Option<&'p Shape> {
    let placeholders = || {
        part.shapes
            .iter()
            .filter_map(|shape| Some((shape, shape.placeholder.as_ref()?)))
    };
    if by_index
        && let Some(index) = placeholder.index
        && let Some((shape, _)) = placeholders().find(|(_, other)| other.index == Some(index))
    {
        return Some(shape);
    }
    let wanted = category(&placeholder.kind);
    placeholders()
        .find(|(_, other)| category(&other.kind) == wanted)
        .map(|(shape, _)| shape)
}

fn category(kind: &str) -> &str {
    match kind {
        "title" | "ctrTitle" => "title",
        "dt" | "ftr" | "sldNum" | "hdr" | "sldImg" => kind,
        _ => "body",
    }
}

/// The master text style a placeholder type draws from: title, body, or other.
fn style(kind: &str) -> usize {
    match category(kind) {
        "title" => 0,
        "body" => 1,
        _ => 2,
    }
}

fn off_slide(rect: Rect, size: Rect) -> bool {
    size.width > 0.0
        && size.height > 0.0
        && (rect.x >= size.width
            || rect.y >= size.height
            || rect.x + rect.width <= 0.0
            || rect.y + rect.height <= 0.0)
}
