use std::borrow::Cow;
use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::xml::{XmlReader, is_on, next, number, skip};
use crate::ExtractError;
use crate::formats::ooxml::attr;
use crate::render::Emphasis;

/// The longest `basedOn` chain followed, which also stops style cycles.
const MAX_INHERITANCE: usize = 16;

/// Run formatting where `None` defers to the style underneath.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RunProperties {
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    caps: Option<bool>,
    hidden: Option<bool>,
    size: Option<u16>,
}

impl RunProperties {
    /// Fills properties this one leaves unset from `base`.
    pub(super) fn or(self, base: Self) -> Self {
        Self {
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            strike: self.strike.or(base.strike),
            caps: self.caps.or(base.caps),
            hidden: self.hidden.or(base.hidden),
            size: self.size.or(base.size),
        }
    }

    pub(super) fn emphasis(self) -> Emphasis {
        Emphasis {
            bold: self.bold == Some(true),
            italic: self.italic == Some(true),
            strike: self.strike == Some(true),
        }
    }

    pub(super) fn caps(self) -> bool {
        self.caps == Some(true)
    }

    pub(super) fn hidden(self) -> bool {
        self.hidden == Some(true)
    }

    /// Font size in half points, defaulting to Word's 10 points.
    pub(super) fn size(self) -> u16 {
        self.size.unwrap_or(20)
    }
}

/// Paragraph formatting that decides structure, where `None` defers to the style.
#[derive(Clone, Debug, Default)]
pub(super) struct ParagraphProperties {
    pub style: Option<String>,
    /// Outline level from 0 for a top heading; 9 marks body text.
    pub outline: Option<u8>,
    pub numbering: Option<u32>,
    pub level: Option<u8>,
    pub page_break_before: Option<bool>,
    /// Present when the paragraph ends a section.
    pub section: Option<Section>,
}

/// The parts of a section's layout that carry text or break pages.
#[derive(Clone, Debug, Default)]
pub(super) struct Section {
    pub new_page: bool,
    /// Relationship ids of the header on the section's first page, then on its other pages.
    pub headers: [Option<String>; 2],
    /// Relationship ids of the footer on the section's first page, then on its other pages.
    pub footers: [Option<String>; 2],
}

impl ParagraphProperties {
    fn or(mut self, base: &Self) -> Self {
        self.outline = self.outline.or(base.outline);
        self.numbering = self.numbering.or(base.numbering);
        self.level = self.level.or(base.level);
        self.page_break_before = self.page_break_before.or(base.page_break_before);
        self
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Style {
    pub paragraph: ParagraphProperties,
    pub run: RunProperties,
    pub title: bool,
    /// The depth of a table of contents entry style, from 0 for `toc 1`.
    pub toc: Option<u8>,
}

/// Styles with their `basedOn` chains already applied.
#[derive(Debug, Default)]
pub(super) struct Styles {
    styles: HashMap<String, Style>,
    default_paragraph: Option<String>,
    defaults: RunProperties,
}

impl Styles {
    pub(super) fn parse(xml: &str) -> Result<Self, ExtractError> {
        let mut reader = Reader::from_str(xml);
        let mut declared: HashMap<String, (Option<String>, Style)> = HashMap::new();
        let mut current: Option<(String, Option<String>, Style)> = None;
        let mut default_paragraph = None;
        let mut defaults = RunProperties::default();
        loop {
            match next(&mut reader)? {
                Event::Start(element) => match element.local_name().as_ref() {
                    "style" => {
                        let id = attr(&element, "styleId").unwrap_or_default().into_owned();
                        if attr(&element, "type").as_deref() == Some("paragraph")
                            && attr(&element, "default")
                                .is_some_and(|value| value == "1" || value == "true")
                        {
                            default_paragraph = Some(id.clone());
                        }
                        current = Some((id, None, Style::default()));
                    }
                    "pPr" => match &mut current {
                        Some((_, _, style)) => {
                            read_paragraph_properties(&mut reader, &mut style.paragraph)?
                        }
                        None => skip(&mut reader, &element)?,
                    },
                    "rPr" => match &mut current {
                        Some((_, _, style)) => {
                            drop(read_run_properties(&mut reader, &mut style.run)?)
                        }
                        None => drop(read_run_properties(&mut reader, &mut defaults)?),
                    },
                    "tblStylePr" | "pPrDefault" => skip(&mut reader, &element)?,
                    _ => {}
                },
                Event::Empty(element) => match (element.local_name().as_ref(), &mut current) {
                    ("name", Some((_, _, style))) => {
                        let name = attr(&element, "val")
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        style.title = name == "title";
                        style.toc = name
                            .strip_prefix("toc ")
                            .and_then(|level| level.parse::<u8>().ok())
                            .filter(|level| (1..=9).contains(level))
                            .map(|level| level - 1);
                        if let Some(level) = name
                            .strip_prefix("heading ")
                            .and_then(|level| level.parse::<u8>().ok())
                            && (1..=9).contains(&level)
                        {
                            style.paragraph.outline = style.paragraph.outline.or(Some(level - 1));
                        }
                    }
                    ("basedOn", Some((_, based_on, _))) => {
                        *based_on = attr(&element, "val").map(Cow::into_owned);
                    }
                    _ => {}
                },
                Event::End(element) if element.local_name().as_ref() == "style" => {
                    if let Some((id, based_on, style)) = current.take() {
                        declared.insert(id, (based_on, style));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        let styles = declared
            .iter()
            .map(|(id, (based_on, style))| {
                let mut style = style.clone();
                let mut parent = based_on.as_deref();
                for _ in 0..MAX_INHERITANCE {
                    let Some((grandparent, base)) = parent.and_then(|parent| declared.get(parent))
                    else {
                        break;
                    };
                    style.paragraph = style.paragraph.or(&base.paragraph);
                    style.run = style.run.or(base.run);
                    style.title |= base.title;
                    style.toc = style.toc.or(base.toc);
                    parent = grandparent.as_deref();
                }
                (id.clone(), style)
            })
            .collect();
        Ok(Self {
            styles,
            default_paragraph,
            defaults,
        })
    }

    /// The paragraph style `id`, falling back to the document's default paragraph style.
    pub(super) fn paragraph(&self, id: Option<&str>) -> Option<&Style> {
        id.and_then(|id| self.styles.get(id)).or_else(|| {
            self.default_paragraph
                .as_ref()
                .and_then(|id| self.styles.get(id))
        })
    }

    pub(super) fn get(&self, id: &str) -> Option<&Style> {
        self.styles.get(id)
    }

    pub(super) fn defaults(&self) -> RunProperties {
        self.defaults
    }
}

/// Reads a `pPr` element just opened, through its end tag.
pub(super) fn read_paragraph_properties(
    reader: &mut XmlReader<'_>,
    properties: &mut ParagraphProperties,
) -> Result<(), ExtractError> {
    loop {
        match next(reader)? {
            Event::Start(element) if element.local_name().as_ref() == "sectPr" => {
                properties.section = Some(read_section(reader)?);
            }
            Event::Start(element)
                if matches!(element.local_name().as_ref(), "rPr" | "pPrChange") =>
            {
                skip(reader, &element)?;
            }
            Event::Start(element) | Event::Empty(element) => match element.local_name().as_ref() {
                "pStyle" => properties.style = attr(&element, "val").map(Cow::into_owned),
                "outlineLvl" => properties.outline = number(&element),
                "numId" => properties.numbering = number(&element),
                "ilvl" => properties.level = number(&element),
                "pageBreakBefore" => properties.page_break_before = Some(is_on(&element)),
                "sectPr" => {
                    properties.section = Some(Section {
                        new_page: true,
                        ..Section::default()
                    });
                }
                _ => {}
            },
            Event::End(element) if element.local_name().as_ref() == "pPr" => return Ok(()),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

/// Reads an `rPr` element just opened, through its end tag, and returns its character style.
pub(super) fn read_run_properties(
    reader: &mut XmlReader<'_>,
    properties: &mut RunProperties,
) -> Result<Option<String>, ExtractError> {
    let mut style = None;
    loop {
        match next(reader)? {
            Event::Start(element) if element.local_name().as_ref() == "rPrChange" => {
                skip(reader, &element)?;
            }
            Event::Start(element) | Event::Empty(element) => match element.local_name().as_ref() {
                "rStyle" => style = attr(&element, "val").map(Cow::into_owned),
                "b" => properties.bold = Some(is_on(&element)),
                "i" => properties.italic = Some(is_on(&element)),
                "strike" | "dstrike" => properties.strike = Some(is_on(&element)),
                "caps" => properties.caps = Some(is_on(&element)),
                "vanish" => properties.hidden = Some(is_on(&element)),
                "sz" => properties.size = number(&element).or(properties.size),
                _ => {}
            },
            Event::End(element) if element.local_name().as_ref() == "rPr" => return Ok(style),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

/// Reads a `sectPr` element just opened, through its end tag.
pub(super) fn read_section(reader: &mut XmlReader<'_>) -> Result<Section, ExtractError> {
    let mut section = Section {
        new_page: true,
        ..Section::default()
    };
    let mut title_page = false;
    let mut depth = 0_usize;
    loop {
        let event = next(reader)?;
        if let Event::Start(element) | Event::Empty(element) = &event {
            match element.local_name().as_ref() {
                "type" => {
                    section.new_page = !matches!(
                        attr(element, "val").as_deref(),
                        Some("continuous" | "nextColumn")
                    );
                }
                "titlePg" => title_page = is_on(element),
                name @ ("headerReference" | "footerReference") => {
                    let slots = if name == "headerReference" {
                        &mut section.headers
                    } else {
                        &mut section.footers
                    };
                    let slot = match attr(element, "type").as_deref() {
                        Some("first") => Some(0),
                        Some("even") => None,
                        _ => Some(1),
                    };
                    if let Some(slot) = slot {
                        slots[slot] = attr(element, "id").map(Cow::into_owned);
                    }
                }
                _ => {}
            }
        }
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => {
                if !title_page {
                    section.headers[0] = None;
                    section.footers[0] = None;
                }
                return Ok(section);
            }
            Event::End(_) => depth -= 1,
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}
