use quick_xml::events::BytesStart;

use super::xml::{Malformed, Node, Result, Xml, attr, flag, local, number, prefixed_attr};

const MAX_SHAPES: usize = 10_000;
const MAX_GROUP_DEPTH: usize = 64;

/// A parsed slide, slide layout, slide master or notes slide.
#[derive(Debug, Default)]
pub(super) struct Part {
    pub hidden: bool,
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
    Table(Vec<Vec<String>>),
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

#[derive(Debug)]
pub(super) struct Paragraph {
    pub level: u8,
    pub bullet: Option<Bullet>,
    pub text: String,
    /// The largest explicit font size of the paragraph's text, in hundredths of a point.
    pub size: Option<i64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Bullet {
    None,
    Unordered,
    Ordered,
}

pub(super) type Levels = [Option<Bullet>; 9];

#[derive(Debug)]
pub(super) enum Error {
    Malformed,
    TooManyShapes,
}

impl From<Malformed> for Error {
    fn from(_: Malformed) -> Self {
        Self::Malformed
    }
}

pub(super) fn parse(text: &str) -> std::result::Result<Part, Error> {
    let mut xml = Xml::new(text);
    let mut part = Part::default();
    let mut budget = MAX_SHAPES;
    let mut root = true;
    loop {
        match xml.next()? {
            Node::Open(element) | Node::Leaf(element) if root => {
                root = false;
                part.hidden =
                    attr(&element, "show").is_some_and(|show| matches!(&*show, "0" | "false"));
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
) -> std::result::Result<(), Error> {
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
                    Ok(()) => {}
                    Err(Error::TooManyShapes) => over_limit = true,
                    Err(Error::Malformed) => return Err(Malformed),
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
        return Err(Error::TooManyShapes);
    }
    Ok(())
}

fn group_transform(xml: &mut Xml, outer: Transform) -> Result<Transform> {
    let (mut offset, mut extent) = ((0.0, 0.0), (0.0, 0.0));
    let (mut child_offset, mut child_extent) = ((0.0, 0.0), (0.0, 0.0));
    xml.descend(|_, element, _| {
        let pair = |x, y| {
            (
                number(element, x).unwrap_or(0) as f64,
                number(element, y).unwrap_or(0) as f64,
            )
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
                name = Some(attr(element, "name").unwrap_or_default().into_owned());
                hidden = flag(element, "hidden");
                alt = ["descr", "title"]
                    .into_iter()
                    .filter_map(|key| attr(element, key))
                    .map(|text| description(&text))
                    .find(|text| !text.is_empty())
                    .unwrap_or_default();
                false
            }
            "ph" => {
                placeholder = Some(Placeholder {
                    kind: attr(element, "type").map_or_else(|| "obj".to_owned(), String::from),
                    index: number(element, "idx"),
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
    Ok((!hidden).then_some(Shape {
        name: name.unwrap_or_default(),
        placeholder,
        rect,
        levels,
        content,
    }))
}

/// Alternative text without Office's automatic captioning note, or nothing
/// when the text is only an image's address or file name.
fn description(text: &str) -> String {
    let text = text
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            !line.starts_with("Description automatically generated")
                && !line.starts_with("Description generated with")
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    let file = !text.contains(' ')
        && text.rsplit_once('.').is_some_and(|(_, extension)| {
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
        match local(element) {
            "off" => {
                rect.x = number(element, "x").unwrap_or(0) as f64;
                rect.y = number(element, "y").unwrap_or(0) as f64;
            }
            "ext" => {
                rect.width = number(element, "cx").unwrap_or(0) as f64;
                rect.height = number(element, "cy").unwrap_or(0) as f64;
            }
            _ => {}
        }
        Ok(false)
    })?;
    Ok(rect)
}

fn text_body(xml: &mut Xml) -> Result<(Levels, Vec<Paragraph>)> {
    let mut own = Levels::default();
    let mut paragraphs = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "lstStyle" if open => {
                own = levels(xml)?;
                true
            }
            "p" if open => {
                paragraphs.push(paragraph(xml)?);
                true
            }
            "p" => {
                paragraphs.push(Paragraph {
                    level: 0,
                    bullet: None,
                    text: String::new(),
                    size: None,
                });
                false
            }
            _ => false,
        })
    })?;
    Ok((own, paragraphs))
}

/// Bullets per indent level from a list style or master text style.
fn levels(xml: &mut Xml) -> Result<Levels> {
    let mut levels = Levels::default();
    let mut current = None;
    let mut depth = 0usize;
    loop {
        match xml.next()? {
            Node::Open(element) => {
                depth += 1;
                if depth == 1 {
                    current = level_index(&element);
                } else if let Some(bullet) = bullet(&element) {
                    set(&mut levels, current, bullet);
                }
            }
            Node::Leaf(element) => {
                if let Some(bullet) = bullet(&element).filter(|_| depth > 0) {
                    set(&mut levels, current, bullet);
                }
            }
            Node::Close if depth == 0 => return Ok(levels),
            Node::Close => depth -= 1,
            Node::Text(_) => {}
            Node::Eof => return Err(Malformed),
        }
    }
}

fn level_index(element: &BytesStart) -> Option<usize> {
    let name = local(element);
    let digit = name.strip_prefix("lvl")?.strip_suffix("pPr")?;
    digit
        .parse::<usize>()
        .ok()
        .filter(|level| (1..=9).contains(level))
        .map(|level| level - 1)
}

fn set(levels: &mut Levels, level: Option<usize>, bullet: Bullet) {
    if let Some(slot) = level.and_then(|level| levels.get_mut(level)) {
        *slot = Some(bullet);
    }
}

fn bullet(element: &BytesStart) -> Option<Bullet> {
    match local(element) {
        "buNone" => Some(Bullet::None),
        "buChar" | "buBlip" => Some(Bullet::Unordered),
        "buAutoNum" => Some(Bullet::Ordered),
        _ => None,
    }
}

fn paragraph(xml: &mut Xml) -> Result<Paragraph> {
    let mut paragraph = Paragraph {
        level: 0,
        bullet: None,
        text: String::new(),
        size: None,
    };
    let mut run_size = None;
    xml.descend(|xml, element, open| {
        if let Some(bullet) = bullet(element) {
            paragraph.bullet = Some(bullet);
        }
        Ok(match local(element) {
            "pPr" => {
                paragraph.level = number(element, "lvl")
                    .and_then(|level| u8::try_from(level.clamp(0, 8)).ok())
                    .unwrap_or(0);
                false
            }
            "r" | "fld" => {
                run_size = None;
                false
            }
            "rPr" => {
                run_size = number(element, "sz");
                false
            }
            "t" if open => {
                let text = xml.text()?.replace('\u{b}', "\n");
                if !text.trim().is_empty() {
                    paragraph.size = paragraph.size.max(run_size);
                }
                paragraph.text.push_str(&text);
                true
            }
            "br" => {
                paragraph.text.push('\n');
                if open {
                    xml.skip(element)?;
                }
                open
            }
            _ => false,
        })
    })?;
    Ok(paragraph)
}

fn table(xml: &mut Xml) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "tr" => {
                rows.push(Vec::new());
                false
            }
            "tc" => {
                let merged = flag(element, "hMerge") || flag(element, "vMerge");
                let mut text = String::new();
                if open {
                    let paragraphs = cell(xml)?;
                    if !merged {
                        text = join(&paragraphs);
                    }
                }
                if let Some(row) = rows.last_mut() {
                    row.push(text);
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

/// Paragraph texts joined into one line.
pub(super) fn join(paragraphs: &[Paragraph]) -> String {
    let mut line = String::new();
    for word in paragraphs
        .iter()
        .flat_map(|paragraph| paragraph.text.split_whitespace())
    {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    line
}
