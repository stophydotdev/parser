use super::paragraph::{Levels, Paragraph, levels, text_body};
use super::xml::{Node, Result, Xml, attrs, flag, integer, local, prefixed_attr, truthy};
use crate::ExtractError;

pub(super) const MAX_SHAPES: usize = 10_000;
const MAX_GROUP_DEPTH: usize = 64;

/// A parsed slide, slide layout, slide master or notes slide.
#[derive(Debug, Default)]
pub(super) struct Part {
    pub hidden: bool,
    pub hide_master_shapes: bool,
    pub shapes: Vec<Shape>,
    /// Master text styles for titles, body placeholders, and other text.
    pub styles: [Levels; 3],
}

#[derive(Debug)]
pub(super) struct Shape {
    pub name: String,
    pub placeholder: Option<Placeholder>,
    pub rect: Option<Rect>,
    /// Bullets set by the shape's own list style, per indent level.
    pub levels: Levels,
    pub content: Content,
}

#[derive(Debug)]
pub(super) enum Content {
    Text(Vec<Paragraph>),
    /// Rows of cells. A cell that a merged neighbor covers is empty.
    Table(Vec<Vec<Vec<Paragraph>>>),
    Image(String),
    /// A chart, by relationship ID.
    Chart(String),
    /// A SmartArt diagram, by the relationship ID of its data.
    Diagram(String),
    None,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Placeholder {
    pub kind: String,
    pub index: Option<i64>,
}

/// A rectangle in slide coordinates, in English Metric Units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::formats) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Parses a part, which is unreadable when it is malformed and too large when it has
/// more shapes than the parser follows.
pub(super) fn parse(text: &str) -> Result<Part> {
    let mut xml = Xml::new(text);
    let mut part = Part::default();
    let mut budget = MAX_SHAPES;
    let mut root = true;
    loop {
        match xml.next()? {
            Node::Open(element) | Node::Leaf(element) if root => {
                root = false;
                let [show, show_master] = attrs(&element, ["show", "showMasterSp"]);
                let hidden = |value: &str| matches!(value, "0" | "false" | "off");
                part.hidden = show.as_deref().is_some_and(hidden);
                part.hide_master_shapes = show_master.as_deref().is_some_and(hidden);
            }
            Node::Open(element) => match local(&element) {
                "spTree" => tree(
                    &mut xml,
                    Transform::default(),
                    0,
                    &mut part.shapes,
                    &mut budget,
                )?,
                "titleStyle" => part.styles[0] = levels(&mut xml)?,
                "bodyStyle" => part.styles[1] = levels(&mut xml)?,
                "otherStyle" => part.styles[2] = levels(&mut xml)?,
                "extLst" | "timing" | "transition" => xml.skip(&element)?,
                _ => {}
            },
            Node::Eof => return Ok(part),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Transform {
    scale_x: f64,
    scale_y: f64,
    offset_x: f64,
    offset_y: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale_x: 1.0,
            scale_y: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

impl Transform {
    fn apply(self, rect: Rect) -> Rect {
        Rect {
            x: rect.x * self.scale_x + self.offset_x,
            y: rect.y * self.scale_y + self.offset_y,
            width: rect.width * self.scale_x,
            height: rect.height * self.scale_y,
        }
    }
}

fn tree(
    xml: &mut Xml,
    outer: Transform,
    depth: usize,
    shapes: &mut Vec<Shape>,
    budget: &mut usize,
) -> Result<()> {
    let mut transform = outer;
    let mut hidden = false;
    let mut over_limit = false;
    xml.descend(|xml, element, open| {
        let name = local(element);
        if matches!(
            name,
            "sp" | "pic" | "graphicFrame" | "grpSp" | "cxnSp" | "contentPart"
        ) {
            if *budget == 0 {
                over_limit = true;
                xml.skip(element)?;
                return Ok(true);
            }
            *budget -= 1;
        }
        if name == "cNvPr" {
            hidden = flag(element, "hidden");
        }
        if !open {
            return Ok(false);
        }
        Ok(match name {
            "xfrm" => {
                transform = group_transform(xml, outer)?;
                true
            }
            "grpSp" if hidden || depth == MAX_GROUP_DEPTH => {
                over_limit |= !hidden;
                xml.skip(element)?;
                true
            }
            "grpSp" => {
                match tree(xml, transform, depth + 1, shapes, budget) {
                    Err(ExtractError::TooLarge) => over_limit = true,
                    result => result?,
                }
                true
            }
            "sp" | "pic" | "graphicFrame" => {
                if let Some(shape) = shape(xml, transform)?
                    && !hidden
                {
                    shapes.push(shape);
                }
                true
            }
            "cxnSp" | "contentPart" => {
                xml.skip(element)?;
                true
            }
            _ => false,
        })
    })?;
    if over_limit {
        return Err(ExtractError::TooLarge);
    }
    Ok(())
}

fn group_transform(xml: &mut Xml, outer: Transform) -> Result<Transform> {
    let (mut offset, mut extent) = ((0.0, 0.0), (0.0, 0.0));
    let (mut child_offset, mut child_extent) = ((0.0, 0.0), (0.0, 0.0));
    xml.descend(|_, element, _| {
        let pair = |x, y| {
            let [x, y] = attrs(element, [x, y]).map(|value| integer(value).unwrap_or(0) as f64);
            (x, y)
        };
        match local(element) {
            "off" => offset = pair("x", "y"),
            "ext" => extent = pair("cx", "cy"),
            "chOff" => child_offset = pair("x", "y"),
            "chExt" => child_extent = pair("cx", "cy"),
            _ => {}
        }
        Ok(false)
    })?;
    let scale = |extent: f64, child: f64| if child > 0.0 { extent / child } else { 1.0 };
    let (scale_x, scale_y) = (
        scale(extent.0, child_extent.0),
        scale(extent.1, child_extent.1),
    );
    Ok(Transform {
        scale_x: outer.scale_x * scale_x,
        scale_y: outer.scale_y * scale_y,
        offset_x: outer.offset_x + outer.scale_x * (offset.0 - child_offset.0 * scale_x),
        offset_y: outer.offset_y + outer.scale_y * (offset.1 - child_offset.1 * scale_y),
    })
}

fn shape(xml: &mut Xml, transform: Transform) -> Result<Option<Shape>> {
    let mut name = None;
    let mut hidden = false;
    let mut placeholder = None;
    let mut rect = None;
    let mut levels = Levels::default();
    let mut content = Content::None;
    let mut alt = String::new();
    let mut picture = false;
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "cNvPr" if name.is_none() => {
                let [own, flagged, descr, title] =
                    attrs(element, ["name", "hidden", "descr", "title"]);
                name = Some(own.unwrap_or_default().into_owned());
                hidden = flagged.is_some_and(|value| truthy(&value));
                alt = [descr, title]
                    .into_iter()
                    .flatten()
                    .map(|text| description(&text))
                    .find(|text| !text.is_empty())
                    .unwrap_or_default();
                false
            }
            "ph" => {
                let [kind, index] = attrs(element, ["type", "idx"]);
                placeholder = Some(Placeholder {
                    kind: kind.map_or_else(|| "obj".to_owned(), String::from),
                    index: integer(index),
                });
                false
            }
            "blipFill" if open => {
                picture = true;
                xml.skip(element)?;
                true
            }
            "xfrm" if open => {
                rect = Some(transform.apply(xfrm(xml)?));
                true
            }
            "txBody" if open => {
                let (own, paragraphs) = text_body(xml)?;
                levels = own;
                content = Content::Text(paragraphs);
                true
            }
            "tbl" if open => {
                content = Content::Table(table(xml)?);
                true
            }
            "chart" => {
                if let Some(id) = prefixed_attr(element, "id") {
                    content = Content::Chart(id.into_owned());
                }
                false
            }
            "relIds" => {
                if let Some(id) = prefixed_attr(element, "dm") {
                    content = Content::Diagram(id.into_owned());
                }
                false
            }
            _ => false,
        })
    })?;
    if picture && matches!(content, Content::None) {
        content = Content::Image(alt);
    }
    let title = placeholder
        .as_ref()
        .is_some_and(|placeholder| matches!(placeholder.kind.as_str(), "title" | "ctrTitle"));
    Ok((!hidden || title).then_some(Shape {
        name: name.unwrap_or_default(),
        placeholder,
        rect,
        levels,
        content,
    }))
}

/// Alternative text, or nothing when Office generated it automatically or
/// the text is only an image's address or file name.
fn description(text: &str) -> String {
    if text.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("Description automatically generated")
            || line.starts_with("Description generated with")
    }) {
        return String::new();
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let file = text.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(
            extension.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "emf" | "wmf" | "svg"
        )
    });
    if file || text.contains("://") {
        String::new()
    } else {
        text
    }
}

fn xfrm(xml: &mut Xml) -> Result<Rect> {
    let mut rect = Rect::default();
    xml.descend(|_, element, _| {
        let pair = |x, y| attrs(element, [x, y]).map(|value| integer(value).unwrap_or(0) as f64);
        match local(element) {
            "off" => [rect.x, rect.y] = pair("x", "y"),
            "ext" => [rect.width, rect.height] = pair("cx", "cy"),
            _ => {}
        }
        Ok(false)
    })?;
    Ok(rect)
}

fn table(xml: &mut Xml) -> Result<Vec<Vec<Vec<Paragraph>>>> {
    let mut rows: Vec<Vec<Vec<Paragraph>>> = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "tr" => {
                rows.push(Vec::new());
                false
            }
            "tc" => {
                let merged = flag(element, "hMerge") || flag(element, "vMerge");
                let mut paragraphs = Vec::new();
                if open {
                    let read = cell(xml)?;
                    if !merged {
                        paragraphs = read;
                    }
                }
                if let Some(row) = rows.last_mut() {
                    row.push(paragraphs);
                }
                open
            }
            _ => false,
        })
    })?;
    Ok(rows)
}

fn cell(xml: &mut Xml) -> Result<Vec<Paragraph>> {
    let mut paragraphs = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(if local(element) == "txBody" && open {
            paragraphs = text_body(xml)?.1;
            true
        } else {
            false
        })
    })?;
    Ok(paragraphs)
}
