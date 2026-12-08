use std::collections::HashSet;

use quick_xml::events::Event;

use super::xml::{truthy, xml_error};
use super::{Budget, ExtractError};
use crate::formats::ooxml::{Package, Relationships, Xml, attr, escape, item, push_reference};
use crate::model::Block;
use crate::render::{Emphasis, Inline};

/// What an anchored drawing object shows as text.
enum Item {
    /// A shape's paragraphs or a picture's description.
    Text(Vec<String>),
    /// A chart, by its relationship id.
    Chart(String),
}

struct Anchor {
    row: u32,
    column: u32,
    items: Vec<Item>,
}

/// The text of the drawings on a sheet, in the order they sit on it: shape text, picture
/// descriptions, and each chart's title, axes and series. Text repeated across objects, such as
/// a watermark, appears once.
pub(super) fn blocks(
    package: &mut Package<'_>,
    relationships: &Relationships,
    budget: &mut Budget,
) -> Result<Vec<Block>, ExtractError> {
    let mut blocks = Vec::new();
    let mut seen = HashSet::new();
    for drawing in relationships.parts("drawing") {
        let mut anchors = match package.xml(&drawing.target)? {
            Some(mut xml) => anchors(&mut xml)?,
            None => continue,
        };
        anchors.sort_by_key(|anchor| (anchor.row, anchor.column));
        let mut charts = None;
        for item in anchors.into_iter().flat_map(|anchor| anchor.items) {
            match item {
                Item::Text(paragraphs) => {
                    for text in paragraphs {
                        if seen.insert(text.clone()) {
                            budget.text(text.len())?;
                            blocks.push(Block::Paragraph(escape(&text)));
                        }
                    }
                }
                Item::Chart(id) => {
                    if charts.is_none() {
                        charts = Some(package.relationships(&drawing.target)?);
                    }
                    let target = charts
                        .as_ref()
                        .and_then(|charts| charts.target(&id))
                        .map(str::to_owned);
                    if let Some(target) = target
                        && let Some(mut xml) = package.xml(&target)?
                    {
                        blocks.extend(chart(&mut xml, budget)?);
                    }
                }
            }
        }
    }
    Ok(blocks)
}

fn anchors(xml: &mut Xml<'_, '_>) -> Result<Vec<Anchor>, ExtractError> {
    let mut anchors = Vec::new();
    let mut anchor: Option<Anchor> = None;
    let mut from = false;
    let mut picture = false;
    let mut paragraphs: Option<Vec<String>> = None;
    let mut capture = false;
    let mut raw = String::new();
    let mut buffer = Vec::new();
    loop {
        let event = xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?;
        match &event {
            Event::Start(element) | Event::Empty(element) => match element.local_name().as_ref() {
                "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor" => {
                    anchor = Some(Anchor {
                        row: 0,
                        column: 0,
                        items: Vec::new(),
                    });
                }
                "from" => from = true,
                "row" | "col" if from => {
                    raw.clear();
                    capture = true;
                }
                "pic" => picture = true,
                "cNvPr" if picture => {
                    if let (Some(anchor), Some(description)) = (&mut anchor, attr(element, "descr"))
                        && !description.trim().is_empty()
                    {
                        anchor
                            .items
                            .push(Item::Text(vec![description.trim().to_owned()]));
                    }
                }
                "txBody" => paragraphs = Some(Vec::new()),
                "p" if paragraphs.is_some() => raw.clear(),
                "t" if paragraphs.is_some() => capture = true,
                "chart" => {
                    if let (Some(anchor), Some(id)) = (&mut anchor, attr(element, "id")) {
                        anchor.items.push(Item::Chart(id.into_owned()));
                    }
                }
                _ => {}
            },
            Event::Text(text) if capture => raw.push_str(text),
            Event::GeneralRef(reference) if capture => push_reference(&mut raw, reference),
            Event::Eof => return Ok(anchors),
            _ => {}
        }
        let closed = match &event {
            Event::End(element) => Some(element.local_name()),
            Event::Empty(element) => Some(element.local_name()),
            _ => None,
        };
        match closed.as_ref().map(AsRef::as_ref) {
            Some(position @ ("row" | "col")) if from => {
                capture = false;
                let value = raw.trim().parse().unwrap_or(0);
                if let Some(anchor) = &mut anchor {
                    if position == "row" {
                        anchor.row = value;
                    } else {
                        anchor.column = value;
                    }
                }
            }
            Some("from") => from = false,
            Some("t") => capture = false,
            Some("p") => {
                if let Some(paragraphs) = &mut paragraphs
                    && !raw.trim().is_empty()
                {
                    paragraphs.push(raw.split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
            Some("txBody") => {
                if let (Some(paragraphs), Some(anchor)) = (paragraphs.take(), &mut anchor)
                    && !paragraphs.is_empty()
                {
                    anchor.items.push(Item::Text(paragraphs));
                }
            }
            Some("pic") => picture = false,
            Some("twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor") => {
                anchors.extend(anchor.take());
            }
            _ => {}
        }
        buffer.clear();
    }
}

/// The elements of a chart part that decide where its text belongs.
#[derive(Clone, Copy, PartialEq)]
enum Tag {
    Chart,
    Title,
    Axis,
    Name,
    Text,
    Other,
}

/// A chart's title in bold, then its axis titles and distinct series names. Series values and
/// formatting are skipped unread, since they are most of the part.
fn chart(xml: &mut Xml<'_, '_>, budget: &mut Budget) -> Result<Vec<Block>, ExtractError> {
    let mut path: Vec<Tag> = Vec::new();
    let mut title = String::new();
    let mut axes = Vec::new();
    let mut axis: Option<Axis> = None;
    let mut series: Vec<String> = Vec::new();
    let mut name: Option<String> = None;
    let mut buffer = Vec::new();
    let mut skipped = Vec::new();
    loop {
        match xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?
        {
            Event::Start(element) => {
                let tag = match element.local_name().as_ref() {
                    "cat" | "val" | "xVal" | "yVal" | "bubbleSize" | "spPr" | "txPr" | "dLbls"
                    | "extLst" => {
                        xml.read_to_end_into(element.name(), &mut skipped)
                            .map_err(|error| xml_error(&error))?;
                        skipped.clear();
                        buffer.clear();
                        continue;
                    }
                    "chart" => Tag::Chart,
                    "title" => Tag::Title,
                    "valAx" | "catAx" | "dateAx" | "serAx" => {
                        axis = Some(Axis {
                            direction: "Horizontal",
                            title: String::new(),
                            deleted: false,
                        });
                        Tag::Axis
                    }
                    "ser" => {
                        name = Some(String::new());
                        Tag::Other
                    }
                    "tx" => Tag::Name,
                    "t" | "v" => Tag::Text,
                    _ => Tag::Other,
                };
                path.push(tag);
            }
            Event::Empty(element) => {
                let value = attr(&element, "val");
                match (element.local_name().as_ref(), &mut axis) {
                    ("axPos", Some(axis)) => {
                        let horizontal = matches!(value.as_deref(), Some("b" | "t"));
                        axis.direction = if horizontal { "Horizontal" } else { "Vertical" };
                    }
                    ("delete", Some(axis)) => axis.deleted = value.as_deref().is_none_or(truthy),
                    _ => {}
                }
            }
            Event::Text(text) if path.last() == Some(&Tag::Text) => {
                let owner = path
                    .iter()
                    .rposition(|tag| *tag == Tag::Title)
                    .and_then(|title| path.get(title.checked_sub(1)?));
                match owner {
                    Some(Tag::Chart) => title.push_str(&text),
                    Some(Tag::Axis) => {
                        if let Some(axis) = &mut axis {
                            axis.title.push_str(&text);
                        }
                    }
                    _ if path.contains(&Tag::Name) => {
                        if let Some(name) = &mut name {
                            name.push_str(&text);
                        }
                    }
                    _ => {}
                }
            }
            Event::End(element) => {
                path.pop();
                match element.local_name().as_ref() {
                    "valAx" | "catAx" | "dateAx" | "serAx" => axes.extend(
                        axis.take()
                            .filter(|axis| !axis.deleted && !axis.title.trim().is_empty()),
                    ),
                    "ser" => series.extend(name.take().filter(|name| !name.trim().is_empty())),
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    summary(&title, axes, series, budget)
}

/// A chart axis: the direction it runs, its title, and whether the chart hides it.
struct Axis {
    direction: &'static str,
    title: String,
    deleted: bool,
}

fn summary(
    title: &str,
    axes: Vec<Axis>,
    mut series: Vec<String>,
    budget: &mut Budget,
) -> Result<Vec<Block>, ExtractError> {
    let mut names = HashSet::new();
    series.retain(|name| names.insert(name.clone()));
    let mut blocks = Vec::new();
    if !title.trim().is_empty() {
        budget.text(title.len())?;
        let mut inline = Inline::default();
        let bold = Emphasis {
            bold: true,
            ..Emphasis::default()
        };
        inline.text(title, bold);
        blocks.push(Block::Paragraph(inline.finish()));
    }
    let mut items: Vec<String> = axes
        .into_iter()
        .map(|axis| format!("{} axis: {}", axis.direction, escape(&axis.title)))
        .collect();
    if !series.is_empty() {
        items.push(format!("Series: {}", escape(&series.join(", "))));
    }
    budget.text(items.iter().map(String::len).sum())?;
    if !items.is_empty() {
        let items = items.into_iter().map(|text| item(0, None, text)).collect();
        blocks.push(Block::List(items));
    }
    Ok(blocks)
}
