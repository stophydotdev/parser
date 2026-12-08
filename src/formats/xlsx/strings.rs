use std::collections::HashMap;

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, Event};

use super::styles::set_emphasis;
use super::xml::xml_error;
use super::{Budget, ExtractError};
use crate::formats::ooxml::{Xml, attr};
use crate::render::{Emphasis, Inline};

/// The workbook's shared string table, stored in one buffer.
#[derive(Default)]
pub(super) struct SharedStrings {
    text: String,
    ends: Vec<usize>,
    /// Markdown for the strings whose runs carry emphasis, which `rich` marks.
    styled: HashMap<usize, String>,
    rich: Vec<bool>,
}

impl SharedStrings {
    pub(super) fn styled(&self, index: usize) -> Option<&str> {
        if !self.rich.get(index).copied().unwrap_or(false) {
            return None;
        }
        self.styled.get(&index).map(String::as_str)
    }

    pub(super) fn get(&self, index: usize) -> Option<&str> {
        let end = *self.ends.get(index)?;
        let start = index
            .checked_sub(1)
            .map_or(0, |previous| self.ends[previous]);
        Some(&self.text[start..end])
    }
}

pub(super) fn read(
    xml: &mut Xml<'_, '_>,
    budget: &mut Budget,
) -> Result<SharedStrings, ExtractError> {
    let mut strings = SharedStrings::default();
    let mut raw = String::new();
    let mut buffer = Vec::new();
    let mut capture = false;
    let mut phonetic = false;
    let mut runs: Vec<(usize, Emphasis)> = Vec::new();
    let mut properties = false;
    loop {
        match xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?
        {
            Event::Start(element) => match element.local_name().as_ref() {
                "t" => capture = !phonetic,
                "rPh" => phonetic = true,
                "si" => {
                    raw.clear();
                    runs.clear();
                }
                "r" if !phonetic => runs.push((raw.len(), Emphasis::default())),
                "rPr" => properties = true,
                _ => {}
            },
            Event::Empty(element) if properties => {
                if let Some((_, emphasis)) = runs.last_mut() {
                    let name = element.local_name();
                    set_emphasis(emphasis, name.as_ref(), attr(&element, "val").as_deref());
                }
            }
            Event::End(element) => match element.local_name().as_ref() {
                "t" => capture = false,
                "rPh" => phonetic = false,
                "rPr" => properties = false,
                "si" => {
                    let start = strings.text.len();
                    push_clean(&mut strings.text, &raw);
                    budget.text(strings.text.len() - start)?;
                    let rich = runs
                        .iter()
                        .any(|(_, emphasis)| *emphasis != Emphasis::default());
                    if rich {
                        let styled = styled(&raw, &runs);
                        budget.text(styled.len())?;
                        strings.styled.insert(strings.ends.len(), styled);
                    }
                    strings.rich.push(rich);
                    strings.ends.push(strings.text.len());
                }
                _ => {}
            },
            Event::Empty(element) if element.local_name().as_ref() == "si" => {
                strings.rich.push(false);
                strings.ends.push(strings.text.len());
            }
            Event::Text(text) if capture => raw.push_str(&text),
            Event::GeneralRef(reference) if capture => push_reference(&mut raw, &reference),
            Event::Eof => return Ok(strings),
            _ => {}
        }
        buffer.clear();
    }
}

/// Builds Markdown from runs that start at the given offsets of `raw`.
fn styled(raw: &str, runs: &[(usize, Emphasis)]) -> String {
    let mut inline = Inline::default();
    let mut text = String::new();
    for (index, (start, emphasis)) in runs.iter().enumerate() {
        let end = runs.get(index + 1).map_or(raw.len(), |(end, _)| *end);
        text.clear();
        decode(&mut text, raw.get(*start..end).unwrap_or_default());
        inline.text(&text, *emphasis);
    }
    inline.finish()
}

pub(super) fn push_reference(output: &mut String, reference: &BytesRef<'_>) {
    if let Ok(Some(char)) = reference.resolve_char_ref() {
        output.push(char);
    } else if let Some(text) = resolve_predefined_entity(reference) {
        output.push_str(text);
    }
}

/// Appends text with `_xHHHH_` escapes decoded and control characters other than whitespace
/// dropped.
fn decode(output: &mut String, raw: &str) {
    let mut rest = raw;
    while let Some(char) = rest.chars().next() {
        let (char, len) = match escaped(rest) {
            Some(decoded) => (decoded, 7),
            None => (char, char.len_utf8()),
        };
        rest = &rest[len..];
        if char.is_whitespace() || !char.is_control() {
            output.push(char);
        }
    }
}

/// Appends cell text on one line: decodes `_xHHHH_` escapes, collapses whitespace and drops
/// control characters.
pub(super) fn push_clean(output: &mut String, raw: &str) {
    let start = output.len();
    let mut space = false;
    let mut rest = raw;
    while let Some(char) = rest.chars().next() {
        let (char, len) = match escaped(rest) {
            Some(decoded) => (decoded, 7),
            None => (char, char.len_utf8()),
        };
        rest = &rest[len..];
        if char.is_whitespace() {
            space = output.len() > start;
        } else if !char.is_control() {
            if space {
                output.push(' ');
                space = false;
            }
            output.push(char);
        }
    }
}

fn escaped(text: &str) -> Option<char> {
    let hex = text.strip_prefix("_x")?.get(..5)?.strip_suffix('_')?;
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)
}
