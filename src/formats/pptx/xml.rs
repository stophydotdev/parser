use std::borrow::Cow;

use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use crate::ParseError;

pub(super) struct Xml<'a> {
    reader: Reader<&'a [u8]>,
}

pub(super) enum Node<'a> {
    Open(BytesStart<'a>),
    Leaf(BytesStart<'a>),
    Close,
    Text(Cow<'a, str>),
    Eof,
}

pub(super) type Result<T> = std::result::Result<T, ParseError>;

pub(super) const MALFORMED: ParseError = ParseError::InvalidPresentation;

impl<'a> Xml<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            reader: Reader::from_str(text),
        }
    }

    pub fn next(&mut self) -> Result<Node<'a>> {
        loop {
            return Ok(match self.reader.read_event().map_err(|_| MALFORMED)? {
                Event::Start(element) => Node::Open(element),
                Event::Empty(element) => Node::Leaf(element),
                Event::End(_) => Node::Close,
                Event::Text(text) => Node::Text(text.xml10_content()),
                Event::CData(text) => Node::Text(text.xml10_content()),
                Event::GeneralRef(reference) => {
                    Node::Text(match reference.resolve_char_ref().map_err(|_| MALFORMED)? {
                        Some(character) => Cow::Owned(character.to_string()),
                        None => Cow::Borrowed(resolve_predefined_entity(&reference).unwrap_or("")),
                    })
                }
                Event::Eof => Node::Eof,
                Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => continue,
            });
        }
    }

    pub fn skip(&mut self, element: &BytesStart) -> Result<()> {
        self.reader
            .read_to_end(element.name())
            .map_err(|_| MALFORMED)?;
        Ok(())
    }

    /// Markup-compatibility fallbacks are skipped, so only the preferred choice is visited.
    pub fn descend(
        &mut self,
        mut visit: impl FnMut(&mut Self, &BytesStart<'a>, bool) -> Result<bool>,
    ) -> Result<()> {
        let mut depth = 0usize;
        loop {
            match self.next()? {
                Node::Open(element) if local(&element) == "Fallback" => self.skip(&element)?,
                Node::Open(element) => {
                    if !visit(self, &element, true)? {
                        depth += 1;
                    }
                }
                Node::Leaf(element) => {
                    visit(self, &element, false)?;
                }
                Node::Close if depth == 0 => return Ok(()),
                Node::Close => depth -= 1,
                Node::Text(_) => {}
                Node::Eof => return Err(MALFORMED),
            }
        }
    }

    pub fn text(&mut self) -> Result<String> {
        let mut text = String::new();
        let mut depth = 0usize;
        loop {
            match self.next()? {
                Node::Text(part) => text.push_str(&part),
                Node::Open(_) => depth += 1,
                Node::Close if depth == 0 => return Ok(text),
                Node::Close => depth -= 1,
                Node::Leaf(_) => {}
                Node::Eof => return Err(MALFORMED),
            }
        }
    }
}

pub(super) fn local<'e>(element: &'e BytesStart) -> &'e str {
    element.local_name().into_inner()
}

pub(super) fn attr<'e>(element: &'e BytesStart, key: &str) -> Option<Cow<'e, str>> {
    find(element, |name| name == key)
}

pub(super) fn prefixed_attr<'e>(element: &'e BytesStart, local: &str) -> Option<Cow<'e, str>> {
    find(element, |name| {
        name.split_once(':')
            .is_some_and(|(prefix, rest)| rest == local && prefix != "xmlns")
    })
}

fn find<'e>(element: &'e BytesStart, matches: impl Fn(&str) -> bool) -> Option<Cow<'e, str>> {
    element
        .attributes()
        .flatten()
        .find(|attribute| matches(attribute.key.into_inner()))
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
}

pub(super) fn attrs<'e, const N: usize>(
    element: &'e BytesStart,
    keys: [&str; N],
) -> [Option<Cow<'e, str>>; N] {
    let mut values = [const { None }; N];
    for attribute in element.attributes().with_checks(false).flatten() {
        if let Some(index) = keys
            .iter()
            .position(|key| *key == attribute.key.into_inner())
        {
            values[index] = attribute.normalized_value(XmlVersion::Implicit1_0).ok();
        }
    }
    values
}

pub(super) fn number(element: &BytesStart, key: &str) -> Option<i64> {
    integer(attr(element, key))
}

pub(super) fn flag(element: &BytesStart, key: &str) -> bool {
    attr(element, key).is_some_and(|value| truthy(&value))
}

pub(super) fn integer(value: Option<Cow<str>>) -> Option<i64> {
    value?.trim().parse().ok()
}

pub(super) fn truthy(value: &str) -> bool {
    matches!(value.trim(), "1" | "true" | "on")
}
