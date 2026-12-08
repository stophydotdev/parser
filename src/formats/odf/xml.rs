use std::borrow::Cow;
use std::io::{self, BufRead};

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::styles::Styles;
use crate::ExtractError;

/// Element nesting a document may use before it is refused.
const MAX_DEPTH: usize = 256;

pub(super) type Xml<'p> = Reader<Box<dyn BufRead + 'p>>;

/// Receives the elements and text inside `office:body`.
pub(super) trait Body {
    /// Opens an element and returns whether to visit its content. Every element that returns
    /// `true` is later closed with [`Body::close`]; the others are skipped whole.
    fn open(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Result<bool, ExtractError>;
    fn close(&mut self, styles: &Styles) -> Result<(), ExtractError>;
    fn text(&mut self, text: &str);
}

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Root,
    Styles,
    Body,
}

/// Streams one XML part: style definitions to `styles` and the document body to `body`.
pub(super) fn read(
    xml: &mut Xml<'_>,
    styles: &mut Styles,
    body: &mut impl Body,
) -> Result<(), ExtractError> {
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    let mut skip = 0usize;
    let mut zone = Zone::Root;
    loop {
        let event = xml.read_event_into(&mut buffer).map_err(|error| {
            if matches!(&error, quick_xml::Error::Io(error) if error.kind() == io::ErrorKind::FileTooLarge)
            {
                ExtractError::TooLarge
            } else {
                ExtractError::InvalidOpenDocument
            }
        })?;
        let (element, empty) = match event {
            Event::Start(element) => (element, false),
            Event::Empty(element) => (element, true),
            Event::End(_) if skip > 0 => {
                skip -= 1;
                buffer.clear();
                continue;
            }
            Event::End(_) => {
                depth -= 1;
                match zone {
                    Zone::Body if depth > 1 => body.close(styles)?,
                    Zone::Styles if depth > 1 => styles.close(),
                    _ => zone = Zone::Root,
                }
                buffer.clear();
                continue;
            }
            Event::Text(text) if skip == 0 && zone == Zone::Body => {
                body.text(&text);
                buffer.clear();
                continue;
            }
            Event::CData(text) if skip == 0 && zone == Zone::Body => {
                body.text(&text.xml10_content());
                buffer.clear();
                continue;
            }
            Event::GeneralRef(reference) if skip == 0 && zone == Zone::Body => {
                if let Ok(Some(char)) = reference.resolve_char_ref() {
                    body.text(char.encode_utf8(&mut [0; 4]));
                } else if let Some(text) = resolve_predefined_entity(&reference) {
                    body.text(text);
                }
                buffer.clear();
                continue;
            }
            Event::Eof if depth == 0 => return Ok(()),
            Event::Eof => return Err(ExtractError::InvalidOpenDocument),
            _ => {
                buffer.clear();
                continue;
            }
        };
        if skip > 0 {
            skip += usize::from(!empty);
            buffer.clear();
            continue;
        }
        let descend = match (zone, depth) {
            (_, 0) => true,
            (Zone::Root, 1) => {
                zone = match element.name().as_ref() {
                    name @ ("office:styles"
                    | "office:automatic-styles"
                    | "office:master-styles") => {
                        styles.automatic = name == "office:automatic-styles";
                        Zone::Styles
                    }
                    "office:body" => Zone::Body,
                    _ => Zone::Root,
                };
                zone != Zone::Root
            }
            (Zone::Styles, _) => styles.open(&element),
            (Zone::Body, _) => body.open(&element, styles)?,
            (Zone::Root, _) => false,
        };
        if !descend {
            skip = usize::from(!empty);
        } else if empty {
            match zone {
                Zone::Body if depth > 1 => body.close(styles)?,
                Zone::Styles if depth > 1 => styles.close(),
                _ if depth == 1 => zone = Zone::Root,
                _ => {}
            }
        } else {
            depth += 1;
            if depth > MAX_DEPTH {
                return Err(ExtractError::TooLarge);
            }
        }
        buffer.clear();
    }
}

/// An attribute's unescaped value, by qualified name such as `text:style-name`.
pub(super) fn attribute<'e>(element: &'e BytesStart<'_>, name: &str) -> Option<Cow<'e, str>> {
    element
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|attribute| attribute.key.as_ref() == name)
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
}

/// The attributes of an element that have one of the `wanted` qualified names, with their
/// unescaped values, read in one pass. Other values are never unescaped.
pub(super) fn attributes<'e>(
    element: &'e BytesStart<'_>,
    wanted: &'static [&'static str],
) -> impl Iterator<Item = (&'e str, Cow<'e, str>)> {
    let mut attributes = element.attributes();
    attributes.with_checks(false);
    attributes
        .flatten()
        .filter(|attribute| wanted.contains(&attribute.key.0))
        .filter_map(|attribute| {
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
            Some((attribute.key.0, value))
        })
}

/// A positive count attribute such as `table:number-columns-repeated`, defaulting to one.
pub(super) fn count(element: &BytesStart<'_>, name: &str) -> u32 {
    attribute(element, name)
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(1)
}

/// A length such as `2.5cm` or `1in`, in millimeters.
pub(super) fn length(value: &str) -> Option<f64> {
    let value = value.trim();
    let split = value
        .find(|char: char| char.is_ascii_alphabetic() || char == '%')
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let number: f64 = number.trim().parse().ok()?;
    let scale = match unit {
        "mm" => 1.0,
        "cm" => 10.0,
        "in" | "inch" => 25.4,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        "px" => 25.4 / 96.0,
        "m" => 1000.0,
        _ => return None,
    };
    Some(number * scale).filter(|millimeters| millimeters.is_finite())
}

#[cfg(test)]
mod tests {
    use super::length;

    #[test]
    fn converts_lengths_to_millimeters() {
        assert_eq!(length("2.5cm"), Some(25.0));
        assert_eq!(length("1in"), Some(25.4));
        assert_eq!(length("72pt"), Some(25.4));
        assert_eq!(length("-3mm"), Some(-3.0));
        assert_eq!(length("12"), None);
        assert_eq!(length("50%"), None);
    }
}
