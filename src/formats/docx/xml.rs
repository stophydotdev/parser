use std::str::FromStr;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::ExtractError;
use crate::formats::ooxml::{attr, push_reference};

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

/// What reads one part: its reader, or a parser that owns it.
pub(super) trait Source<'x> {
    fn reader(&mut self) -> &mut XmlReader<'x>;
}

impl<'x> Source<'x> for XmlReader<'x> {
    fn reader(&mut self) -> &mut XmlReader<'x> {
        self
    }
}

/// Reads through the first end tag named `end`, passing each element and whether it has
/// content to `visit`. Content that `visit` leaves unread is read on, not skipped.
pub(super) fn scan<'x, S: Source<'x>>(
    source: &mut S,
    end: &str,
    mut visit: impl FnMut(&mut S, BytesStart<'x>, bool) -> Result<(), ExtractError>,
) -> Result<(), ExtractError> {
    loop {
        match next(source.reader())? {
            Event::Start(element) => visit(source, element, true)?,
            Event::Empty(element) => visit(source, element, false)?,
            Event::End(element) if element.local_name().as_ref() == end => return Ok(()),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

pub(super) fn number<T: FromStr>(element: &BytesStart<'_>) -> Option<T> {
    attr(element, "val")?.trim().parse().ok()
}

/// Reads an on/off property, which is on unless its value turns it off.
pub(super) fn is_on(element: &BytesStart<'_>) -> bool {
    attr(element, "val").is_none_or(|value| !matches!(value.as_ref(), "0" | "false" | "off"))
}

/// Reads the text content of the element just opened, through its end tag.
pub(super) fn read_text(reader: &mut XmlReader<'_>) -> Result<String, ExtractError> {
    let mut text = String::new();
    let mut depth = 0_usize;
    loop {
        match next(reader)? {
            Event::Text(content) => text.push_str(&content.xml10_content()),
            Event::CData(content) => text.push_str(&content.xml10_content()),
            Event::GeneralRef(entity) => push_reference(&mut text, &entity),
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => return Ok(text),
            Event::End(_) => depth -= 1,
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}
