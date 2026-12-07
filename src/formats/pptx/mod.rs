mod chart;
mod diagram;
mod order;
mod package;
mod slide;
mod xml;

use std::collections::HashMap;

use rayon::prelude::*;

use self::package::{Package, Relationship};
use self::slide::{Bullet, Content, Part, Placeholder, Rect, Shape};
use self::xml::{Node, Xml, local, number, prefixed_attr};
use crate::model::{Block, ListItem};
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Whether the bytes are a PowerPoint package (`.pptx`, `.pptm`, `.ppsx`, or a template).
pub(super) fn is_presentation(bytes: &[u8]) -> bool {
    Package::open(bytes).is_some_and(|mut package| matches!(package.presentation(), Ok(Some(_))))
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
    let mut package = Package::open(bytes).ok_or(ExtractError::InvalidPresentation)?;
    let main = package
        .presentation()?
        .ok_or(ExtractError::InvalidPresentation)?;
    let text = package
        .read(&main)?
        .ok_or(ExtractError::InvalidPresentation)?;
    let (ids, size) = presentation(&text).ok_or(ExtractError::InvalidPresentation)?;
    let relationships = package.relationships(&main)?;
    let slides: Vec<Option<&str>> = ids.iter().map(|id| target(&relationships, id)).collect();
    let total_pages = slides.len();
    if let Some(range) = &pages
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }

    let loaded = pages
        .unwrap_or(1..=total_pages)
        .into_par_iter()
        .map_init(
            || package.clone(),
            |package, number| {
                let name = slides[number - 1].ok_or(ExtractError::PageFailed { page: number })?;
                load(package, name, number)
            },
        )
        .collect::<Result<Vec<_>, _>>()?;
    let mut templates = HashMap::new();
    for slide in loaded.iter().flatten() {
        if let Some(layout) = &slide.layout {
            template(&mut package, &mut templates, layout, true)?;
        }
    }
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

/// The slide relationship IDs in presentation order, and the slide size.
fn presentation(text: &str) -> Option<(Vec<String>, Rect)> {
    let mut xml = Xml::new(text);
    let mut ids = Vec::new();
    let mut size = Rect::default();
    loop {
        match xml.next().ok()? {
            Node::Open(element) if matches!(local(&element), "defaultTextStyle" | "extLst") => {
                xml.skip(&element).ok()?;
            }
            Node::Open(element) | Node::Leaf(element) => match local(&element) {
                "sldId" => ids.extend(prefixed_attr(&element, "id").map(String::from)),
                "sldSz" => {
                    size.width = number(&element, "cx").unwrap_or(0) as f64;
                    size.height = number(&element, "cy").unwrap_or(0) as f64;
                }
                _ => {}
            },
            Node::Eof => return Some((ids, size)),
            _ => {}
        }
    }
}

fn target<'r>(relationships: &'r [Relationship], id: &str) -> Option<&'r str> {
    relationships
        .iter()
        .find(|relationship| relationship.id == id && !relationship.external)
        .map(|relationship| relationship.target.as_str())
}

/// A visible slide with everything it references, ready to compose.
struct Loaded {
    number: usize,
    part: Part,
    layout: Option<String>,
    /// Blocks for charts and diagrams, by relationship ID.
    graphics: HashMap<String, Vec<Block>>,
    notes: Vec<Block>,
}

fn load(package: &mut Package, name: &str, number: usize) -> Result<Option<Loaded>, ExtractError> {
    let failed = || ExtractError::PageFailed { page: number };
    let text = package.read(name)?.ok_or_else(failed)?;
    let part = slide::parse(&text).map_err(|error| match error {
        slide::Error::TooManyShapes => ExtractError::TooLarge,
        slide::Error::Malformed => failed(),
    })?;
    if part.hidden {
        return Ok(None);
    }
    let relationships = package.relationships(name)?;
    let find = |kind: &str| {
        relationships
            .iter()
            .find(|relationship| relationship.kind == kind && !relationship.external)
            .map(|relationship| relationship.target.clone())
    };
    let layout = find("slideLayout");
    let notes = match find("notesSlide") {
        Some(notes) => notes_blocks(package, &notes)?,
        None => Vec::new(),
    };
    let mut graphics = HashMap::new();
    for shape in &part.shapes {
        let (Content::Chart(id) | Content::Diagram(id)) = &shape.content else {
            continue;
        };
        let Some(text) = target(&relationships, id)
            .map(|target| package.read(target))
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
        graphics,
        notes,
    }))
}

fn notes_blocks(package: &mut Package, name: &str) -> Result<Vec<Block>, ExtractError> {
    let Some(text) = package.read(name)? else {
        return Ok(Vec::new());
    };
    let part = match slide::parse(&text) {
        Ok(part) => part,
        Err(slide::Error::TooManyShapes) => return Err(ExtractError::TooLarge),
        Err(slide::Error::Malformed) => return Ok(Vec::new()),
    };
    let mut blocks = Vec::new();
    for shape in &part.shapes {
        if let (Some(placeholder), Content::Text(paragraphs)) = (&shape.placeholder, &shape.content)
            && placeholder.kind == "body"
        {
            text_blocks(paragraphs, |paragraph| paragraph.bullet, &mut blocks);
        }
    }
    if !blocks.is_empty() {
        blocks.insert(
            0,
            Block::Heading {
                level: 2,
                text: "Notes".to_owned(),
            },
        );
    }
    Ok(blocks)
}

/// A parsed layout or master, and the master a layout inherits from.
struct Template {
    part: Part,
    master: Option<String>,
}

fn template(
    package: &mut Package,
    templates: &mut HashMap<String, Template>,
    name: &str,
    layout: bool,
) -> Result<(), ExtractError> {
    if templates.contains_key(name) {
        return Ok(());
    }
    let part = match package.read(name)?.map(|text| slide::parse(&text)) {
        Some(Ok(part)) => part,
        Some(Err(slide::Error::TooManyShapes)) => return Err(ExtractError::TooLarge),
        Some(Err(slide::Error::Malformed)) | None => Part::default(),
    };
    let master = if layout {
        package
            .relationships(name)?
            .into_iter()
            .find(|relationship| relationship.kind == "slideMaster" && !relationship.external)
            .map(|relationship| relationship.target)
    } else {
        None
    };
    if let Some(master) = &master {
        template(package, templates, master, false)?;
    }
    templates.insert(name.to_owned(), Template { part, master });
    Ok(())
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
    let fallback = if titled {
        None
    } else {
        fallback_title(shapes, size)
    };
    let mut titles = Vec::new();
    let mut groups: [Vec<(Rect, Vec<Block>)>; 3] = Default::default();
    for (index, shape) in shapes.iter().enumerate() {
        let mut from = 0;
        if let Some((title, count)) = fallback
            && title == index
            && let Content::Text(paragraphs) = &shape.content
        {
            titles.push(Block::Heading {
                level: 1,
                text: slide::join(&paragraphs[..count]),
            });
            from = count;
        }
        let inherited = shape.placeholder.as_ref().map(inherit);
        let rect = shape
            .rect
            .or_else(|| inherited.as_ref()?.layout?.rect)
            .or_else(|| inherited.as_ref()?.master?.rect);
        if rect.is_some_and(|rect| off_slide(rect, size)) {
            continue;
        }
        let rect = rect.unwrap_or_default();
        let kind = shape
            .placeholder
            .as_ref()
            .map(|placeholder| placeholder.kind.as_str());
        match (kind, &shape.content) {
            (Some("dt" | "ftr" | "sldNum" | "hdr" | "sldImg"), _) => {}
            (Some("title" | "ctrTitle"), Content::Text(paragraphs)) => {
                let text = slide::join(paragraphs);
                if !text.is_empty() {
                    titles.push(Block::Heading { level: 1, text });
                }
            }
            (kind, content) => {
                let mut blocks = Vec::new();
                content_blocks(shape, content, from, inherited.as_ref(), slide, &mut blocks);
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
        let rects: Vec<Rect> = group.iter().map(|(rect, _)| *rect).collect();
        let mut group: Vec<Option<Vec<Block>>> =
            group.into_iter().map(|(_, blocks)| Some(blocks)).collect();
        for index in order::reading_order(&rects) {
            blocks.extend(group[index].take().into_iter().flatten());
        }
    }
    blocks.extend(slide.notes.iter().cloned());
    blocks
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
            let bullet = |paragraph: &slide::Paragraph| {
                let level = usize::from(paragraph.level);
                paragraph.bullet.or(shape.levels[level]).or_else(|| {
                    let inherited = inherited?;
                    inherited
                        .layout
                        .and_then(|shape| shape.levels[level])
                        .or_else(|| inherited.master.and_then(|shape| shape.levels[level]))
                        .or_else(|| inherited.styles.and_then(|styles| styles[level]))
                })
            };
            text_blocks(&paragraphs[from..], bullet, blocks);
        }
        Content::Table(rows) => {
            let rows = compact(rows);
            if !rows.is_empty() {
                blocks.push(Block::Table(rows));
            }
        }
        Content::Image(alt) => {
            if !alt.is_empty() {
                blocks.push(Block::Image { alt: alt.clone() });
            }
        }
        Content::Chart(id) | Content::Diagram(id) => {
            blocks.extend(slide.graphics.get(id).into_iter().flatten().cloned());
        }
        Content::None => {}
    }
}

/// Bullet characters typed into the text instead of set as bullets. Symbol
/// and Wingdings bullets fall in the private use range U+F000 to U+F0FF.
const GLYPHS: [char; 13] = [
    '•', '◦', '▪', '●', '■', '‣', '⁃', '►', '➢', '➤', '✓', '✔', '❖',
];

fn text_blocks(
    paragraphs: &[slide::Paragraph],
    bullet: impl Fn(&slide::Paragraph) -> Option<Bullet>,
    blocks: &mut Vec<Block>,
) {
    let mut items = Vec::new();
    for paragraph in paragraphs {
        let text = paragraph
            .text
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let glyph = text
            .strip_prefix(|first: char| {
                GLYPHS.contains(&first) || ('\u{f000}'..='\u{f0ff}').contains(&first)
            })
            .map(|rest| rest.trim_start().to_owned());
        let text = glyph.clone().unwrap_or(text);
        if text.is_empty() {
            continue;
        }
        match bullet(paragraph).unwrap_or(Bullet::None) {
            Bullet::None if glyph.is_some() => items.push(ListItem {
                depth: paragraph.level,
                ordered: false,
                label: None,
                text,
            }),
            Bullet::None => {
                if !items.is_empty() {
                    blocks.push(Block::List(std::mem::take(&mut items)));
                }
                blocks.push(Block::Paragraph(text));
            }
            kind => items.push(ListItem {
                depth: paragraph.level,
                ordered: kind == Bullet::Ordered,
                label: None,
                text,
            }),
        }
    }
    if !items.is_empty() {
        blocks.push(Block::List(items));
    }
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

/// For a slide without a title placeholder, the text shape that holds its
/// title and how many of its leading paragraphs the title spans: a shape
/// named as a title, or else the opening paragraphs of the one shape with
/// text in the slide's largest font, when that shape starts near the top or
/// is the slide's only text.
fn fallback_title(shapes: &[Shape], size: Rect) -> Option<(usize, usize)> {
    let short = |paragraphs: &[slide::Paragraph]| {
        let text = slide::join(paragraphs);
        let lines = paragraphs
            .iter()
            .filter(|paragraph| !blank(paragraph))
            .count();
        lines <= 3 && text.chars().count() <= 150 && text.chars().any(char::is_alphabetic)
    };
    if let Some(title) = shapes.iter().enumerate().find_map(|(index, shape)| {
        let paragraphs = free_text(shape)?;
        (shape.name.to_lowercase().starts_with("tit") && short(paragraphs))
            .then_some((index, paragraphs.len()))
    }) {
        return Some(title);
    }
    let texts: Vec<(usize, &[slide::Paragraph])> = shapes
        .iter()
        .enumerate()
        .filter_map(|(index, shape)| match &shape.content {
            Content::Text(paragraphs) if !paragraphs.iter().all(blank) => {
                Some((index, paragraphs.as_slice()))
            }
            _ => None,
        })
        .collect();
    let largest = texts
        .iter()
        .flat_map(|(_, paragraphs)| paragraphs.iter())
        .filter(|paragraph| !blank(paragraph))
        .filter_map(|paragraph| paragraph.size)
        .max()
        .filter(|largest| *largest >= 2400)?;
    let in_largest =
        |paragraph: &slide::Paragraph| paragraph.size == Some(largest) && !blank(paragraph);
    let mut holders = texts
        .iter()
        .filter(|(_, paragraphs)| paragraphs.iter().any(in_largest));
    let (index, _) = holders.next()?;
    if holders.next().is_some() {
        return None;
    }
    let paragraphs = free_text(&shapes[*index])?;
    let start = paragraphs.iter().position(|paragraph| !blank(paragraph))?;
    let end = start
        + paragraphs[start..]
            .iter()
            .take_while(|paragraph| in_largest(paragraph) || blank(paragraph))
            .count();
    let top = shapes[*index]
        .rect
        .is_some_and(|rect| rect.y < size.height * 0.3);
    (start < end
        && !paragraphs[end..].iter().any(in_largest)
        && short(&paragraphs[..end])
        && (top || texts.len() == 1))
        .then_some((*index, end))
}

fn free_text(shape: &Shape) -> Option<&[slide::Paragraph]> {
    match &shape.content {
        Content::Text(paragraphs) if shape.placeholder.is_none() => Some(paragraphs),
        _ => None,
    }
}

fn blank(paragraph: &slide::Paragraph) -> bool {
    paragraph.text.trim().is_empty()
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
