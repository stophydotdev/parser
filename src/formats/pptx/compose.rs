use super::Loaded;
use super::order;
use super::paragraph::{Level, Levels, Paragraph, join};
use super::slide::{Content, Part, Placeholder, Rect, Shape};
use super::template::Layers;
use super::text::{cell_text, heading, own, text_blocks};
use super::title::{fallback_title, title_span};
use crate::formats::ooxml::escape;
use crate::formats::xlsx::table::without_empty_columns;
use crate::model::Block;

/// What a slide placeholder inherits from its layout and master; other shapes inherit nothing.
#[derive(Default)]
struct Inherited<'p> {
    layout: Option<&'p Shape>,
    master: Option<&'p Shape>,
    styles: Option<&'p Levels>,
}

pub(super) fn compose(slide: &Loaded, layers: Layers<'_>, size: Rect) -> Vec<Block> {
    let Layers { layout, master, .. } = layers;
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
        shape
            .placeholder
            .as_ref()
            .is_some_and(|placeholder| category(&placeholder.kind) == "title")
            && matches!(&shape.content, Content::Text(paragraphs) if !join(paragraphs).is_empty())
    });
    let inherited: Vec<Inherited> = shapes
        .iter()
        .map(|shape| {
            let placeholder = shape.placeholder.as_ref();
            placeholder.map_or_else(Inherited::default, inherit)
        })
        .collect();
    let rects: Vec<Option<Rect>> = shapes
        .iter()
        .zip(&inherited)
        .map(|(shape, inherited)| {
            shape
                .rect
                .or_else(|| inherited.layout?.rect)
                .or_else(|| inherited.master?.rect)
        })
        .collect();
    let fallback = if titled {
        None
    } else {
        fallback_title(shapes, &rects, size, |index, paragraph| {
            resolve(&shapes[index], &inherited[index], paragraph)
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
        let inherited = &inherited[index];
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
    let text = layers
        .visible_text()
        .filter(|(rect, _)| !off_slide(*rect, size));
    let mut blocks = titles;
    order_blocks(groups, text, &mut blocks);
    blocks.extend(footers);
    blocks.extend(slide.notes.iter().cloned());
    blocks
}

fn order_blocks<'a>(
    groups: [Vec<(Rect, Vec<Block>)>; 3],
    template_text: impl Iterator<Item = &'a (Rect, Vec<Block>)>,
    blocks: &mut Vec<Block>,
) {
    let mut template_text: Vec<_> = template_text.collect();
    template_text.sort_by(|(a, _), (b, _)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut template_text = template_text.into_iter().peekable();
    for group in groups {
        let group = headed(group);
        let rects: Vec<Rect> = group.iter().map(|(rect, _)| *rect).collect();
        let mut group: Vec<Option<Vec<Block>>> =
            group.into_iter().map(|(_, blocks)| Some(blocks)).collect();
        for index in order::reading_order(&rects) {
            while let Some((_, text)) =
                template_text.next_if(|(rect, _)| rect.y + rect.height <= rects[index].y)
            {
                blocks.extend(text.iter().cloned());
            }
            blocks.extend(group[index].take().into_iter().flatten());
        }
    }
    blocks.extend(template_text.flat_map(|(_, text)| text.iter().cloned()));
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
    inherited: &Inherited,
    slide: &Loaded,
    blocks: &mut Vec<Block>,
) {
    match content {
        Content::Text(paragraphs) => {
            let resolve = |paragraph: &Paragraph| resolve(shape, inherited, paragraph);
            text_blocks(&paragraphs[from..], resolve, &slide.links, blocks);
        }
        Content::Table(rows) => {
            let rows = rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| cell_text(cell, &slide.links))
                        .collect::<Vec<_>>()
                })
                .filter(|row| row.iter().any(|cell| !cell.is_empty()))
                .collect();
            let rows = without_empty_columns(rows);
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
fn resolve(shape: &Shape, inherited: &Inherited, paragraph: &Paragraph) -> Level {
    let index = usize::from(paragraph.level);
    let layout = inherited.layout.map(|shape| &shape.levels);
    let master = inherited.master.map(|shape| &shape.levels);
    [layout, master, inherited.styles]
        .into_iter()
        .flatten()
        .fold(own(paragraph).or(shape.levels[index]), |level, levels| {
            level.or(levels[index])
        })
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

pub(super) fn category(kind: &str) -> &str {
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
