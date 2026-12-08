use std::borrow::Cow;

use quick_xml::events::BytesStart;

use super::numbering::Scheme;
use super::xml::{
    Malformed, Node, Result, Xml, attr, attrs, flag, integer, local, number, prefixed_attr, truthy,
};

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

#[derive(Debug, Default)]
pub(super) struct Paragraph {
    pub level: u8,
    pub bullet: Option<Bullet>,
    /// The text in runs of one style, with line breaks as `\n`.
    pub runs: Vec<Run>,
    /// The largest explicit font size of the paragraph's text, in hundredths of a point.
    pub size: Option<i64>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Run {
    pub text: String,
    pub style: Style,
}

/// Character formatting set directly on a run. Unset emphasis comes from the list style.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Style {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: bool,
    /// The relationship ID of the run's hyperlink.
    pub link: Option<String>,
}

impl Paragraph {
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.runs.iter().flat_map(|run| run.text.chars())
    }

    fn push(&mut self, text: String, style: &Style) {
        match self.runs.last_mut() {
            Some(run) if run.style == *style => run.text.push_str(&text),
            _ => self.runs.push(Run {
                text,
                style: style.clone(),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Bullet {
    None,
    Unordered,
    /// Automatic numbering in a scheme, counting from `start`.
    Ordered {
        scheme: Scheme,
        start: u32,
    },
}

/// What a list style or master text style sets for one indent level.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Level {
    pub bullet: Option<Bullet>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// Font size in hundredths of a point.
    pub size: Option<i64>,
}

impl Level {
    /// These settings, with those left unset taken from `other`.
    pub fn or(self, other: Self) -> Self {
        Self {
            bullet: self.bullet.or(other.bullet),
            bold: self.bold.or(other.bold),
            italic: self.italic.or(other.italic),
            size: self.size.or(other.size),
        }
    }
}

pub(super) type Levels = [Level; 9];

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
                paragraphs.push(Paragraph::default());
                false
            }
            _ => false,
        })
    })?;
    Ok((own, paragraphs))
}

/// Bullets and emphasis per indent level from a list style or master text style.
fn levels(xml: &mut Xml) -> Result<Levels> {
    let mut levels = Levels::default();
    let mut current = None;
    let mut depth = 0usize;
    loop {
        let (element, open) = match xml.next()? {
            Node::Open(element) => (element, true),
            Node::Leaf(element) => (element, false),
            Node::Close if depth == 0 => return Ok(levels),
            Node::Close => {
                depth -= 1;
                continue;
            }
            Node::Text(_) => continue,
            Node::Eof => return Err(Malformed),
        };
        if depth == 0 {
            current = level_index(&element);
        } else if let Some(level) = current.and_then(|level| levels.get_mut(level)) {
            if let Some(bullet) = bullet(&element) {
                level.bullet = Some(bullet);
            }
            if local(&element) == "defRPr" {
                let character = character(&element);
                level.bold = character.bold.or(level.bold);
                level.italic = character.italic.or(level.italic);
                level.size = character.size.or(level.size);
            }
        }
        depth += usize::from(open);
    }
}

/// Character properties of a run or list level.
#[derive(Default)]
struct Character {
    bold: Option<bool>,
    italic: Option<bool>,
    strike: bool,
    size: Option<i64>,
}

fn character(element: &BytesStart) -> Character {
    let [bold, italic, strike, size] = attrs(element, ["b", "i", "strike", "sz"]);
    Character {
        bold: bold.map(|value| truthy(&value)),
        italic: italic.map(|value| truthy(&value)),
        strike: strike.is_some_and(|value| value != "noStrike"),
        size: integer(size),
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

fn bullet(element: &BytesStart) -> Option<Bullet> {
    match local(element) {
        "buNone" => Some(Bullet::None),
        "buChar" | "buBlip" => Some(Bullet::Unordered),
        "buAutoNum" => Some(Bullet::Ordered {
            scheme: Scheme::parse(&attr(element, "type").unwrap_or_default()),
            start: number(element, "startAt").map_or(1, |start| start.clamp(1, 32_767) as u32),
        }),
        _ => None,
    }
}

fn paragraph(xml: &mut Xml) -> Result<Paragraph> {
    let mut paragraph = Paragraph::default();
    let mut style = Style::default();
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
                style = Style::default();
                false
            }
            "rPr" => {
                let character = character(element);
                run_size = character.size;
                style.bold = character.bold;
                style.italic = character.italic;
                style.strike = character.strike;
                false
            }
            "hlinkClick" => {
                style.link = prefixed_attr(element, "id")
                    .filter(|id| !id.trim().is_empty())
                    .map(Cow::into_owned);
                if open {
                    xml.skip(element)?;
                }
                open
            }
            "t" if open => {
                let mut text = xml.text()?;
                if text.contains('\u{b}') {
                    text = text.replace('\u{b}', "\n");
                }
                if !text.trim().is_empty() {
                    paragraph.size = paragraph.size.max(run_size);
                }
                paragraph.push(text, &style);
                true
            }
            "br" => {
                paragraph.push("\n".to_owned(), &style);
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

/// Paragraph texts joined into one line.
pub(super) fn join(paragraphs: &[Paragraph]) -> String {
    let mut line = String::new();
    for paragraph in paragraphs {
        let text: String = paragraph.chars().collect();
        for word in text.split_whitespace() {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    line
}
