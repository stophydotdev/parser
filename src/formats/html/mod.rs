mod classify;
mod content;
mod markdown;
mod parse;
mod tag;
mod url;

use std::collections::HashSet;

use self::parse::Document;
use self::tag::Tag;
use super::{Format, title};
use crate::{Error, Options, Page, decode, render};

const SNIFF_BYTES: usize = 1024;
const MARKERS: [&[u8]; 4] = [b"<!doctype html", b"<html", b"<head", b"<body"];

/// Recognizes an HTML document by its `Content-Type`, or by a doctype or an `<html>`, `<head>`
/// or `<body>` tag near its start.
pub(super) fn detect(bytes: &[u8], content_type: Option<&str>) -> bool {
    let media = content_type
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if media.is_some_and(|media| {
        media.eq_ignore_ascii_case("text/html")
            || media.eq_ignore_ascii_case("application/xhtml+xml")
    }) {
        return true;
    }
    let head = match encoding_rs::Encoding::for_bom(bytes) {
        Some((encoding, bom)) if encoding != encoding_rs::UTF_8 => {
            let end = bytes.len().min(bom + 2 * SNIFF_BYTES);
            encoding
                .decode_without_bom_handling(&bytes[bom..end])
                .0
                .into_owned()
                .into_bytes()
        }
        _ => bytes[..bytes.len().min(SNIFF_BYTES)].to_ascii_lowercase(),
    };
    let head = head.to_ascii_lowercase();
    MARKERS
        .iter()
        .any(|marker| memchr::memmem::find(&head, marker).is_some())
}

pub(super) fn parse(
    bytes: &[u8],
    content_type: Option<&str>,
    options: &Options,
) -> Result<crate::Document, Error> {
    if let Some(range) = &options.pages
        && *range.end() > 1
    {
        return Err(Error::PageOutOfRange {
            page: *range.end(),
            total_pages: 1,
        });
    }
    let html = decode::html_text(bytes, content_type);
    let document = parse::parse(&html);
    let declared = document.str(document.base).trim();
    let base = (!declared.is_empty()).then(|| url::resolve(options.base_url.as_deref(), declared));
    let base = base.as_deref().or(options.base_url.as_deref());
    let selection = if options.main_content {
        content::select(&document, &content::stats(&document))
    } else {
        content::Selection::whole(&document)
    };
    let markdown = render::markdown(&markdown::blocks(
        &document,
        &selection.roots,
        &selection.removed,
        base,
    ));
    Ok(crate::Document {
        title: title::clean(document.str(document.title))
            .or_else(|| title::clean(document.str(document.og_title))),
        links: if options.links {
            links(&document, base)
        } else {
            Vec::new()
        },
        ..crate::Document::new(Format::Html, 1, vec![Page::new(1, markdown)])
    })
}

/// The absolute URLs of every link on the page that the Markdown would show as a link,
/// each once, in document order.
fn links(document: &Document, base: Option<&str>) -> Vec<String> {
    let mut seen = HashSet::new();
    document
        .nodes
        .iter()
        .filter(|node| node.tag == Tag::A)
        .filter_map(|node| url::link_target(document.str(node.value)))
        .map(|href| url::resolve(base, href))
        .filter(|url| url::is_absolute(url) && seen.insert(url.clone()))
        .collect()
}
