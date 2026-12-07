use std::borrow::Cow;
use std::str::FromStr;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::ExtractError;

pub(super) type XmlReader<'x> = Reader<&'x [u8]>;

pub(super) fn next<'x>(reader: &mut XmlReader<'x>) -> Result<Event<'x>, ExtractError> {
    reader.read_event().map_err(|_| ExtractError::InvalidDocx)
}

pub(super) fn skip(reader: &mut XmlReader<'_>, start: &BytesStart<'_>) -> Result<(), ExtractError> {
    reader
        .read_to_end(start.name())
        .map(drop)
        .map_err(|_| ExtractError::InvalidDocx)
}

/// Reads an attribute by its local name, ignoring any namespace prefix.
pub(super) fn attr<'a>(element: &'a BytesStart<'_>, name: &str) -> Option<Cow<'a, str>> {
    element
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
}

pub(super) fn number<T: FromStr>(element: &BytesStart<'_>) -> Option<T> {
    attr(element, "val")?.trim().parse().ok()
}

/// Reads an on/off property, which is on unless its value turns it off.
pub(super) fn is_on(element: &BytesStart<'_>) -> bool {
    attr(element, "val").is_none_or(|value| !matches!(value.as_ref(), "0" | "false" | "off"))
}

pub(super) fn reference(reference: &BytesRef<'_>) -> Option<char> {
    match reference.resolve_char_ref() {
        Ok(Some(ch)) => Some(ch),
        Ok(None) => match &**reference {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => None,
        },
        Err(_) => None,
    }
}

/// Reads the text content of the element just opened, through its end tag.
pub(super) fn read_text(reader: &mut XmlReader<'_>) -> Result<String, ExtractError> {
    let mut text = String::new();
    let mut depth = 0_usize;
    loop {
        match next(reader)? {
            Event::Text(content) => text.push_str(&content.xml10_content()),
            Event::CData(content) => text.push_str(&content.xml10_content()),
            Event::GeneralRef(entity) => text.extend(self::reference(&entity)),
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => return Ok(text),
            Event::End(_) => depth -= 1,
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}
