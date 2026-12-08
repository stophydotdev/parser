mod classify;
mod content;
mod markdown;
mod parse;
mod tag;
mod url;

use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, decode, render};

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

pub(super) fn extract(
    bytes: &[u8],
    content_type: Option<&str>,
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions {
        pages,
        base_url,
        whole_page,
        ..
    } = options;
    if let Some(range) = pages {
        if *range.start() == 0 || range.is_empty() {
            return Err(ExtractError::InvalidPageRange);
        }
        if *range.end() > 1 {
            return Err(ExtractError::PageOutOfRange {
                page: *range.end(),
                total_pages: 1,
            });
        }
    }
    let html = decode::html_text(bytes, content_type);
    Ok(ExtractedDocument {
        total_pages: 1,
        pages: vec![ExtractedPage {
            number: 1,
            markdown: markdown(&html, base_url.as_deref(), whole_page),
        }],
    })
}

fn markdown(html: &str, base_url: Option<&str>, whole_page: bool) -> String {
    let document = parse::parse(html);
    let declared = document.str(document.base).trim();
    let base = (!declared.is_empty()).then(|| url::resolve(base_url, declared));
    let base = base.as_deref().or(base_url);
    let selection = if whole_page {
        content::Selection::whole(&document)
    } else {
        content::select(&document, &content::stats(&document))
    };
    render::markdown(&markdown::blocks(
        &document,
        &selection.roots,
        &selection.removed,
        base,
    ))
}
