mod classify;
mod clean;
mod content;
mod markdown;
mod metadata;
mod parse;
mod references;
mod selector;
mod tag;
mod url;

use selector::Selectors;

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
        include,
        exclude,
        cleaned_html,
        ..
    } = options;
    super::wanted(pages, 1)?;
    let include = Selectors::parse(&include)?;
    let exclude = Selectors::parse(&exclude)?;
    let html = decode::html_text(bytes, content_type);
    let document = parse::parse(&html, !include.is_empty() || !exclude.is_empty());
    let declared = document.str(document.base).trim();
    let base = (!declared.is_empty()).then(|| url::resolve(base_url.as_deref(), declared));
    let base = base.as_deref().or(base_url.as_deref());
    let mut selection = if !include.is_empty() {
        selector::selection(&document, &include.matches(&document))
    } else if whole_page {
        content::Selection::whole(&document)
    } else {
        content::select(&document, &content::stats(&document))
    };
    if !exclude.is_empty() {
        for (removed, excluded) in selection.removed.iter_mut().zip(exclude.matches(&document)) {
            *removed |= excluded;
        }
    }
    let markdown = render::markdown(&markdown::blocks(
        &document,
        &selection.roots,
        &selection.removed,
        base,
    ));
    let mut page = ExtractedPage::new(1, markdown);
    if cleaned_html {
        page.html = Some(clean::html(&document, &selection, base));
    }
    let mut extracted = ExtractedDocument::new(1, vec![page]);
    extracted.metadata = metadata::metadata(&document, base);
    (extracted.links, extracted.images) = references::references(&document, &selection, base);
    Ok(extracted)
}
