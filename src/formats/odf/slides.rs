use quick_xml::events::BytesStart;

use super::flow::{Flow, Size, charts};
use super::package::Document;
use super::styles::Styles;
use super::xml::{Body, attribute, length};
use super::{Budget, Paged, Pages};
use crate::ExtractError;
use crate::formats::pptx::order::reading_order;
use crate::formats::pptx::slide::Rect;
use crate::model::Block;

/// Shapes a slide may hold.
const MAX_SHAPES: usize = 10_000;

/// Converts each visible slide, in presentation order, to one page: the title as a heading,
/// then subtitles, other placeholders and free shapes each in reading order, then the notes.
pub(super) fn read(
    document: &mut Document<'_>,
    styles: &mut Styles,
    wanted: Pages,
) -> Result<Paged, ExtractError> {
    let mut flow = Flow::new(false, Budget::default());
    flow.charts = charts(document)?;
    let mut slides = Slides {
        flow,
        wanted,
        total: 0,
        pages: Vec::new(),
        stack: Vec::new(),
        slide: None,
    };
    document.read(styles, &mut slides)?;
    Ok(Paged {
        total: slides.total,
        pages: slides.pages,
    })
}

struct Slides {
    flow: Flow,
    wanted: Pages,
    total: usize,
    pages: Vec<(usize, Vec<Block>)>,
    stack: Vec<Node>,
    slide: Option<Slide>,
}

#[derive(Clone, Copy, PartialEq)]
enum Node {
    Other,
    Slide,
    Group,
    Notes,
    Shape,
    Flow,
}

#[derive(Default)]
struct Slide {
    size: Option<(f64, f64)>,
    titles: Vec<Block>,
    /// Subtitles, other placeholders, and shapes that are not placeholders.
    groups: [Vec<Placed>; 3],
    notes: Vec<Block>,
    shapes: usize,
    shape: Option<(Role, Rect, bool)>,
}

/// A shape's blocks and what decides whether it holds the slide's title.
struct Placed {
    rect: Rect,
    blocks: Vec<Block>,
    named: bool,
    /// The font size and plain text of its first paragraph.
    first: Option<(Size, String)>,
    /// The largest font size of its text.
    top: Size,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Title,
    Group(usize),
    Notes,
}

impl Body for Slides {
    fn open(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Result<bool, ExtractError> {
        let parent = self.stack.last().copied();
        let name = element.name();
        let node = match (parent, name.as_ref()) {
            (Some(Node::Shape | Node::Flow), _) => {
                if !self.flow.open(element, styles)? {
                    return Ok(false);
                }
                Node::Flow
            }
            (_, "draw:page") if self.slide.is_none() => {
                self.total += 1;
                let hidden = styles.hidden_page(attribute(element, "draw:style-name").as_deref());
                if hidden || !self.wanted.contains(self.total) {
                    return Ok(false);
                }
                let size = attribute(element, "draw:master-page-name")
                    .and_then(|master| styles.page_size(&master));
                self.slide = Some(Slide {
                    size,
                    ..Slide::default()
                });
                Node::Slide
            }
            (Some(Node::Slide | Node::Group), "draw:g") => Node::Group,
            (Some(Node::Slide), "presentation:notes") => Node::Notes,
            (Some(Node::Slide | Node::Group | Node::Notes), shape) if is_shape(shape) => {
                let Some(slide) = &mut self.slide else {
                    return Ok(false);
                };
                slide.shapes += 1;
                if slide.shapes > MAX_SHAPES {
                    return Err(ExtractError::TooLarge);
                }
                let class = attribute(element, "presentation:class");
                let placeholder =
                    attribute(element, "presentation:placeholder").as_deref() == Some("true");
                let role = match (parent, class.as_deref()) {
                    (Some(Node::Notes), Some("notes")) if !placeholder => Role::Notes,
                    (Some(Node::Notes), _)
                    | (
                        _,
                        Some(
                            "header" | "footer" | "date-time" | "page-number" | "page" | "handout",
                        ),
                    ) => return Ok(false),
                    _ if placeholder => return Ok(false),
                    (_, Some("title" | "vertical_title")) => Role::Title,
                    (_, Some("subtitle")) => Role::Group(0),
                    (_, Some(_)) => Role::Group(1),
                    (_, None) => Role::Group(2),
                };
                let rect = rect(element);
                if let (Some(rect), Some((width, height))) = (rect, slide.size)
                    && (rect.x >= width
                        || rect.y >= height
                        || rect.x + rect.width <= 0.0
                        || rect.y + rect.height <= 0.0)
                {
                    return Ok(false);
                }
                let named = attribute(element, "draw:name")
                    .is_some_and(|name| name.trim_start().to_lowercase().starts_with("tit"));
                slide.shape = Some((role, rect.unwrap_or_default(), named));
                self.flow.plain = role == Role::Title || named;
                self.flow.open(element, styles)?;
                Node::Shape
            }
            (Some(Node::Slide | Node::Group | Node::Notes), _) => return Ok(false),
            _ => Node::Other,
        };
        self.stack.push(node);
        Ok(true)
    }

    fn close(&mut self, styles: &Styles) -> Result<(), ExtractError> {
        match self.stack.pop() {
            Some(Node::Flow) => self.flow.close(styles)?,
            Some(Node::Shape) => {
                self.flow.close(styles)?;
                self.flow.plain = false;
                let (first, top) = self.flow.lead();
                let first = first.map(|(size, text)| (size, text.to_owned()));
                let blocks = self.flow.take();
                if let Some(slide) = &mut self.slide
                    && let Some((role, rect, named)) = slide.shape.take()
                {
                    match role {
                        Role::Title => {
                            let text = title(&blocks);
                            if !text.is_empty() {
                                slide.titles.push(Block::Heading { level: 1, text });
                            }
                        }
                        Role::Group(group) if !blocks.is_empty() => {
                            slide.groups[group].push(Placed {
                                rect,
                                blocks,
                                named,
                                first,
                                top,
                            });
                        }
                        Role::Group(_) => {}
                        Role::Notes => slide.notes.extend(blocks),
                    }
                }
            }
            Some(Node::Slide) => {
                if let Some(slide) = self.slide.take() {
                    self.pages.push((self.total, compose(slide)));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if matches!(self.stack.last(), Some(Node::Shape | Node::Flow)) {
            self.flow.text(text);
        }
    }
}

fn is_shape(name: &str) -> bool {
    matches!(
        name,
        "draw:frame"
            | "draw:custom-shape"
            | "draw:rect"
            | "draw:ellipse"
            | "draw:circle"
            | "draw:polygon"
            | "draw:polyline"
            | "draw:path"
            | "draw:regular-polygon"
            | "draw:caption"
            | "draw:connector"
            | "draw:line"
            | "draw:measure"
    )
}

/// A shape's bounds in millimeters, from its position and size or its transform.
fn rect(element: &BytesStart<'_>) -> Option<Rect> {
    let get = |name| attribute(element, name).and_then(|value| length(&value));
    let (x, y) = match (get("svg:x"), get("svg:y")) {
        (Some(x), Some(y)) => (x, y),
        _ => translation(&attribute(element, "draw:transform")?)?,
    };
    Some(Rect {
        x,
        y,
        width: get("svg:width").unwrap_or(0.0),
        height: get("svg:height").unwrap_or(0.0),
    })
}

/// The offset of a `draw:transform` such as `rotate (1.57) translate (2cm 3cm)`.
fn translation(transform: &str) -> Option<(f64, f64)> {
    let (_, rest) = transform.split_once("translate")?;
    let inner = rest.trim_start().strip_prefix('(')?.split(')').next()?;
    let mut values = inner.split([' ', ',']).filter(|value| !value.is_empty());
    Some((length(values.next()?)?, length(values.next()?)?))
}

/// A title's text on one line.
fn title(blocks: &[Block]) -> String {
    let mut parts = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(text) | Block::Heading { text, .. } => parts.push(text.as_str()),
            Block::List(items) => parts.extend(items.iter().map(|item| item.text.as_str())),
            Block::Table(_)
            | Block::Grid(_)
            | Block::Image { .. }
            | Block::Code { .. }
            | Block::Quote(_) => {}
        }
    }
    parts
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Font sizes from 24 points up, in hundredths of a millimeter, can set a slide's title.
const TITLE_SIZE: Size = 847;

/// The slide's blocks. A slide without a title placeholder takes its title from a shape named
/// as a title that holds only a short text, or else from the opening paragraph of the one
/// shape whose text is the largest on the slide, when that shape starts near the top or is the
/// slide's only text.
fn compose(mut slide: Slide) -> Vec<Block> {
    let short = |text: &str| text.chars().count() <= 150 && text.chars().any(char::is_alphabetic);
    let free = &mut slide.groups[2];
    if slide.titles.is_empty()
        && let Some(index) = free.iter().position(|placed| {
            placed.named
                && placed.blocks.len() <= 3
                && placed
                    .blocks
                    .iter()
                    .all(|block| matches!(block, Block::Paragraph(_)))
                && short(&title(&placed.blocks))
        })
    {
        let placed = free.remove(index);
        slide.titles.push(Block::Heading {
            level: 1,
            text: title(&placed.blocks),
        });
    }
    let largest = free.iter().map(|placed| placed.top).max().unwrap_or(0);
    let mut holders = free
        .iter()
        .enumerate()
        .filter(|(_, placed)| placed.top == largest);
    if slide.titles.is_empty()
        && largest >= TITLE_SIZE
        && let (Some((index, placed)), None) = (holders.next(), holders.next())
        && let Some((size, text)) = &placed.first
        && *size == largest
        && short(text)
        && matches!(placed.blocks.first(), Some(Block::Paragraph(_)))
        && (free.len() == 1
            || slide
                .size
                .is_none_or(|(_, height)| placed.rect.y < height * 0.3))
    {
        let heading = text.clone();
        let placed = &mut free[index];
        placed.blocks.remove(0);
        slide.titles.push(Block::Heading {
            level: 1,
            text: heading,
        });
    }
    let mut blocks = slide.titles;
    for group in slide.groups {
        let rects: Vec<Rect> = group.iter().map(|placed| placed.rect).collect();
        let mut group: Vec<Option<Vec<Block>>> = group
            .into_iter()
            .map(|placed| Some(placed.blocks))
            .collect();
        for index in reading_order(&rects) {
            blocks.extend(group[index].take().into_iter().flatten());
        }
    }
    if !slide.notes.is_empty() {
        blocks.push(Block::Heading {
            level: 2,
            text: "Notes".to_owned(),
        });
        blocks.extend(slide.notes);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::translation;

    #[test]
    fn reads_translations() {
        assert_eq!(
            translation("rotate (1.5) translate (2cm 3cm)"),
            Some((20.0, 30.0))
        );
        assert_eq!(translation("rotate (1.5)"), None);
    }
}
