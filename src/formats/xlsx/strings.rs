use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, Event};

use super::xml::xml_error;
use super::{Budget, ExtractError};
use crate::formats::ooxml::Xml;

/// The workbook's shared string table, stored in one buffer.
#[derive(Default)]
pub(super) struct SharedStrings {
    text: String,
    ends: Vec<usize>,
}

impl SharedStrings {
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
    loop {
        match xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?
        {
            Event::Start(element) => match element.local_name().as_ref() {
                "t" => capture = !phonetic,
                "rPh" => phonetic = true,
                "si" => raw.clear(),
                _ => {}
            },
            Event::End(element) => match element.local_name().as_ref() {
                "t" => capture = false,
                "rPh" => phonetic = false,
                "si" => {
                    push_clean(&mut strings.text, &raw);
                    budget.text(strings.text.len() - strings.ends.last().copied().unwrap_or(0))?;
                    strings.ends.push(strings.text.len());
                }
                _ => {}
            },
            Event::Empty(element) if element.local_name().as_ref() == "si" => {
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

pub(super) fn push_reference(output: &mut String, reference: &BytesRef<'_>) {
    if let Ok(Some(char)) = reference.resolve_char_ref() {
        output.push(char);
    } else if let Some(text) = resolve_predefined_entity(reference) {
        output.push_str(text);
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
