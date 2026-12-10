use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252, X_USER_DEFINED};

const META_SCAN_BYTES: usize = 16 << 10;
const XML_DECLARATION_BYTES: usize = 1 << 10;

/// The markup whose own declaration of its character set to look for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Markup {
    /// `<meta charset>` or `<meta http-equiv="Content-Type">`.
    Html,
    /// `<?xml encoding="...">`.
    Xml,
    Other,
}

/// The character set of `bytes`, and the length of its byte order mark: from the mark, the
/// `Content-Type` charset, the markup's own declaration, valid UTF-8, or detection, in that
/// order.
pub(super) fn encoding(
    bytes: &[u8],
    content_type: Option<&str>,
    markup: Markup,
) -> (&'static Encoding, usize) {
    if let Some(found) = Encoding::for_bom(bytes) {
        return found;
    }
    let declared = content_type
        .and_then(|content_type| match markup {
            Markup::Html => charset_parameter(content_type),
            Markup::Xml | Markup::Other => transport_charset(content_type),
        })
        .or_else(|| match markup {
            Markup::Html => meta_charset(&bytes[..bytes.len().min(META_SCAN_BYTES)]),
            Markup::Xml => xml_charset(&bytes[..bytes.len().min(XML_DECLARATION_BYTES)]),
            Markup::Other => None,
        });
    let encoding = match declared {
        Some(encoding) => encoding,
        None if std::str::from_utf8(bytes).is_ok() => UTF_8,
        None => {
            let mut detector =
                chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
            detector.feed(bytes, true);
            detector.guess(None, chardetng::Utf8Detection::Allow)
        }
    };
    (encoding, 0)
}

/// Decodes HTML bytes to text using the byte order mark, the `Content-Type` charset, a
/// `<meta>` declaration, or detection, in that order.
pub(crate) fn html_text<'a>(bytes: &'a [u8], content_type: Option<&str>) -> Cow<'a, str> {
    let (encoding, bom) = encoding(bytes, content_type, Markup::Html);
    encoding.decode_without_bom_handling(&bytes[bom..]).0
}

/// The `encoding` an XML declaration names, such as `<?xml version="1.0" encoding="GBK"?>`.
fn xml_charset(head: &[u8]) -> Option<&'static Encoding> {
    let head = head.trim_ascii_start().strip_prefix(b"<?xml")?;
    let declaration = &head[..memchr::memmem::find(head, b"?>")?];
    let declaration = std::str::from_utf8(declaration).ok()?;
    let after = declaration.split_once("encoding")?.1.trim_start();
    let after = after.strip_prefix('=')?.trim_start();
    let quote = after.chars().next().filter(|ch| matches!(ch, '"' | '\''))?;
    let value = after[1..].split(quote).next()?;
    label(value.trim())
}

/// The `Content-Type` charset as named, `UTF-16` included, for bodies that are not HTML.
fn transport_charset(content_type: &str) -> Option<&'static Encoding> {
    content_type.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| {
                Encoding::for_label_no_replacement(
                    value.trim().trim_matches(['"', '\'']).as_bytes(),
                )
            })
            .flatten()
    })
}

fn charset_parameter(content_type: &str) -> Option<&'static Encoding> {
    content_type.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| label(value.trim().trim_matches(['"', '\''])))
            .flatten()
    })
}

fn label(name: &str) -> Option<&'static Encoding> {
    let encoding = Encoding::for_label_no_replacement(name.as_bytes())?;
    Some(if encoding == UTF_16LE || encoding == UTF_16BE {
        UTF_8
    } else if encoding == X_USER_DEFINED {
        WINDOWS_1252
    } else {
        encoding
    })
}

fn meta_charset(head: &[u8]) -> Option<&'static Encoding> {
    let mut at = 0;
    while let Some(offset) = memchr::memchr(b'<', &head[at..]) {
        at += offset + 1;
        let rest = &head[at..];
        if rest.len() > 4 && rest[..4].eq_ignore_ascii_case(b"meta") {
            let end = memchr::memchr(b'>', rest).unwrap_or(rest.len());
            let tag = String::from_utf8_lossy(&rest[4..end]).to_ascii_lowercase();
            if let Some(found) = meta_tag_charset(&tag) {
                return Some(found);
            }
        } else if rest.len() > 4 && rest[..4].eq_ignore_ascii_case(b"body") {
            return None;
        }
    }
    None
}

fn meta_tag_charset(tag: &str) -> Option<&'static Encoding> {
    let mut charset = None;
    let mut equiv = false;
    let mut content = None;
    for (name, value) in attributes(tag) {
        match name {
            "charset" => charset = Some(value),
            "http-equiv" => equiv = value.trim() == "content-type",
            "content" => content = Some(value),
            _ => {}
        }
    }
    if let Some(name) = charset {
        return label(name.trim());
    }
    content
        .filter(|_| equiv)
        .and_then(|content| charset_parameter(&format!("x;{content}")))
}

/// Splits the attributes of a lowercased start tag into names and values.
fn attributes(tag: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = tag;
    std::iter::from_fn(move || {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len())
            .max(1);
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            return Some((name, ""));
        };
        let after = after.trim_start();
        let (value, remaining) = if let Some(quote @ ('"' | '\'')) = after.chars().next() {
            let inner = &after[1..];
            let end = inner.find(quote).unwrap_or(inner.len());
            (&inner[..end], inner.get(end + 1..).unwrap_or_default())
        } else {
            let end = after
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(after.len());
            (&after[..end], &after[end..])
        };
        rest = remaining;
        Some((name, value))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_charset_from_header_then_meta_then_detection() {
        let latin = b"<meta charset=\"windows-1252\"><p>caf\xe9";
        assert_eq!(
            html_text(latin, None),
            "<meta charset=\"windows-1252\"><p>caf\u{e9}"
        );
        assert_eq!(
            html_text(b"<p>caf\xe9", Some("text/html; charset=ISO-8859-1")),
            "<p>caf\u{e9}"
        );
        let equiv = b"<meta http-equiv=Content-Type content=\"text/html; charset=koi8-r\">\xc1";
        assert!(html_text(equiv, None).ends_with('\u{430}'));
        assert_eq!(html_text(b"\xef\xbb\xbf<p>x", None), "<p>x");
        let undeclared = "<p>Fran\u{e7}ais d\u{e9}j\u{e0} \u{e9}t\u{e9} tr\u{e8}s".as_bytes();
        let (latin1, _, _) = WINDOWS_1252.encode(std::str::from_utf8(undeclared).unwrap());
        assert_eq!(
            html_text(&latin1, None),
            std::str::from_utf8(undeclared).unwrap()
        );
    }
}
