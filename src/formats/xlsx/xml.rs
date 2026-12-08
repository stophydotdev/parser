use std::io;

use quick_xml::events::{BytesStart, Event};

use crate::ParseError;
use crate::formats::ooxml::Xml;

pub(super) fn xml_error(error: &quick_xml::Error) -> ParseError {
    match error {
        quick_xml::Error::Io(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            ParseError::TooLarge
        }
        _ => ParseError::InvalidWorkbook,
    }
}

pub(super) enum Tag<'e> {
    Open(&'e BytesStart<'e>),
    Close(&'e str),
}

/// Visits every element of a part that holds no text we need.
pub(super) fn walk(
    xml: &mut Xml<'_, '_>,
    mut visit: impl FnMut(Tag<'_>),
) -> Result<(), ParseError> {
    let mut buffer = Vec::new();
    loop {
        match xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?
        {
            Event::Start(element) => visit(Tag::Open(&element)),
            Event::Empty(element) => {
                visit(Tag::Open(&element));
                visit(Tag::Close(element.local_name().as_ref()));
            }
            Event::End(element) => visit(Tag::Close(element.local_name().as_ref())),
            Event::Eof => return Ok(()),
            _ => {}
        }
        buffer.clear();
    }
}

/// Parses an OOXML boolean attribute value.
pub(super) fn truthy(value: &str) -> bool {
    matches!(value, "1" | "true")
}
