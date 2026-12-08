use std::borrow::Cow;

use super::html;
use super::mime::{self, Fields};
use crate::{ExtractError, ExtractOptions, ExtractedDocument};

const SNIFF_BYTES: usize = 8 << 10;
/// Multiparts opened inside one another before the search for the page gives up.
const MAX_DEPTH: usize = 8;

/// Recognizes a saved web page by the MIME header block that opens it: a `MIME-Version` and
/// a `Content-Type` of `multipart/related` or `text/html`.
pub(super) fn detect(bytes: &[u8]) -> bool {
    if !bytes.first().is_some_and(u8::is_ascii_alphabetic) {
        return false;
    }
    let Some((fields, _)) = Fields::split(&bytes[..bytes.len().min(SNIFF_BYTES)]) else {
        return false;
    };
    fields.get("mime-version").is_some()
        && fields.get("content-type").is_some_and(|content_type| {
            let media = mime::media_type(content_type);
            media.eq_ignore_ascii_case("multipart/related") || is_html(media)
        })
}

/// Converts the page of an MHTML file as a web page, resolving its links against the address
/// it was saved from. Frames and other parts are left out.
pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let (fields, body) = Fields::split(bytes).ok_or(ExtractError::InvalidMhtml)?;
    let saved_from = fields
        .get("snapshot-content-location")
        .or_else(|| fields.get("content-location"))
        .map(str::to_owned);
    let page = page(fields, body, 0).ok_or(ExtractError::InvalidMhtml)?;
    let encoding = page.fields.get("content-transfer-encoding").unwrap_or("");
    let html = if encoding.eq_ignore_ascii_case("quoted-printable") {
        Cow::Owned(mime::quoted_printable(page.body))
    } else if encoding.eq_ignore_ascii_case("base64") {
        Cow::Owned(mime::base64(page.body))
    } else {
        Cow::Borrowed(page.body)
    };
    let base_url = page
        .fields
        .get("content-location")
        .map(str::to_owned)
        .or(saved_from)
        .or(options.base_url);
    html::extract(
        &html,
        page.fields.get("content-type"),
        ExtractOptions {
            base_url,
            ..options
        },
    )
}

struct Part<'a> {
    fields: Fields,
    body: &'a [u8],
}

/// The page of a MIME entity: the entity itself when it is HTML, or in a multipart the part
/// its `start` parameter names, or else the first HTML part, looking inside nested multiparts.
fn page(fields: Fields, body: &[u8], depth: usize) -> Option<Part<'_>> {
    let content_type = fields.get("content-type")?;
    let media = mime::media_type(content_type);
    if is_html(media) {
        return Some(Part { fields, body });
    }
    if depth == MAX_DEPTH || !media.to_ascii_lowercase().starts_with("multipart/") {
        return None;
    }
    let boundary = mime::parameter(content_type, "boundary").filter(|value| !value.is_empty())?;
    let mut parts = parts(body, boundary);
    if let Some(start) = mime::parameter(content_type, "start")
        && let Some(index) = parts
            .iter()
            .position(|part| part.fields.get("content-id") == Some(start))
    {
        let part = parts.swap_remove(index);
        return page(part.fields, part.body, depth + 1);
    }
    parts
        .into_iter()
        .find_map(|part| page(part.fields, part.body, depth + 1))
}

fn is_html(media: &str) -> bool {
    media.eq_ignore_ascii_case("text/html") || media.eq_ignore_ascii_case("application/xhtml+xml")
}

/// The parts of a multipart body, each running from the line after a `--boundary` delimiter
/// to the line break before the next. Delimiters count anywhere in a line, because WebKit wrote
/// them straight after binary parts. A missing closing delimiter ends the last part at the end
/// of the body.
fn parts<'a>(body: &'a [u8], boundary: &str) -> Vec<Part<'a>> {
    let delimiter = format!("--{boundary}");
    let starts: Vec<usize> = memchr::memmem::find_iter(body, delimiter.as_bytes()).collect();
    let mut parts = Vec::new();
    for (index, &start) in starts.iter().enumerate() {
        if body[start + delimiter.len()..].starts_with(b"--") {
            break;
        }
        let end = starts.get(index + 1).map_or(body.len(), |&next| next);
        let Some(line_end) = memchr::memchr(b'\n', &body[start..end]) else {
            continue;
        };
        let content = &body[start + line_end + 1..end];
        let content = content.strip_suffix(b"\n").unwrap_or(content);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        if let Some((fields, body)) = Fields::split(content) {
            parts.push(Part { fields, body });
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(bytes: &[u8]) -> (Fields, &[u8]) {
        Fields::split(bytes).unwrap()
    }

    #[test]
    fn finds_the_page_inside_nested_multiparts() {
        let mhtml = b"MIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\tboundary=\"outer\"\r\n\r\npreamble\r\n--outer\r\nContent-Type: image/png\r\n\r\nPNG\r\n--outer\r\nContent-Type: multipart/alternative; boundary=inner\r\n\r\n--inner\r\nContent-Type: text/html\r\nContent-Location: https://a.example/\r\n\r\n<p>page</p>\r\n--inner--\r\n--outer--\r\n";
        let (fields, body) = split(mhtml);
        let part = page(fields, body, 0).unwrap();
        assert_eq!(part.body, b"<p>page</p>");
        assert_eq!(
            part.fields.get("content-location"),
            Some("https://a.example/")
        );
    }

    #[test]
    fn prefers_the_part_that_start_names() {
        let mhtml = b"MIME-Version: 1.0\nContent-Type: multipart/related; start=<b@x>; boundary=b\n\n--b\nContent-Type: text/html\n\nframe\n--b\nContent-Type: text/html\nContent-ID: <b@x>\n\nmain";
        let (fields, body) = split(mhtml);
        assert_eq!(page(fields, body, 0).unwrap().body, b"main");
    }

    #[test]
    fn tells_saved_pages_from_other_text() {
        assert!(detect(
            b"From: <Saved by Blink>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\ttype=\"text/html\"; boundary=x\r\n\r\n"
        ));
        assert!(!detect(b"Subject: notes\nContent-Type: text/plain\n\nhi"));
        assert!(!detect(b"<html>MIME-Version: 1.0"));
    }
}
