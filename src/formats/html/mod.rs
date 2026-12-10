mod area;
mod classify;
mod clean;
mod content;
mod css;
mod forum;
mod kind;
mod markdown;
mod metadata;
mod parse;
mod product;
mod references;
mod selector;
mod tag;
mod url;

pub(super) use references::is_followable;
use selector::Selectors;

use crate::model::Block;
use crate::{Document, OutputFormat, Page, ParseError, ParseOptions, decode, render};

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
    options: ParseOptions,
) -> Result<Document, ParseError> {
    let ParseOptions {
        pages,
        base_url,
        formats,
        only_main_content,
        include_tags,
        exclude_tags,
        ..
    } = options;
    super::wanted(pages, 1)?;
    let include = Selectors::parse(&include_tags)?;
    let exclude = Selectors::parse(&exclude_tags)?;
    let base_url = base_url.as_deref();
    let html = decode::html_text(bytes, content_type);
    let document = parse::parse(&html, !include.is_empty() || !exclude.is_empty());
    let declared = document.str(document.base).trim();
    let base = (!declared.is_empty()).then(|| url::resolve(base_url, declared));
    let base = base.as_deref().or(base_url);
    let items = metadata::linked_items(&document);
    let metadata = metadata::metadata(&document, base, &items);
    let family = (!include.is_empty() || !exclude.is_empty()).then(|| css::Family::of(&document));
    let mut selection = if let Some(family) = family.as_ref().filter(|_| !include.is_empty()) {
        selector::selection(&document, &include.matches(&document, family))
    } else if !only_main_content {
        content::Selection::whole(&document)
    } else {
        let addresses = [base_url, metadata.canonical_url.as_deref()];
        let kind = kind::Kind::of(&document, &items, &addresses);
        content::select(&document, &content::stats(&document), kind)
    };
    if let Some(family) = family.as_ref().filter(|_| !exclude.is_empty()) {
        for (removed, excluded) in selection
            .removed
            .iter_mut()
            .zip(exclude.matches(&document, family))
        {
            *removed |= excluded;
        }
    }
    let markdown = render::markdown(&markdown::blocks(
        &document,
        &selection.roots,
        &selection.removed,
        base,
        markdown::Headings::DropEmpty,
    ));
    let mut page = Page::new(1, markdown);
    if formats.contains(&OutputFormat::Html) {
        page.html = Some(clean::html(&document, &selection, base));
    }
    if formats.contains(&OutputFormat::RawHtml) {
        page.raw_html = Some(html.into_owned());
    }
    let mut extracted = Document::new(1, vec![page]);
    extracted.metadata = metadata;
    Ok(extracted)
}

/// Converts an HTML fragment, such as a feed item's body, to blocks.
pub(super) fn fragment(html: &str) -> Vec<Block> {
    let document = parse::parse(html, false);
    let selection = content::Selection::whole(&document);
    markdown::blocks(
        &document,
        &selection.roots,
        &selection.removed,
        None,
        markdown::Headings::Keep,
    )
}

/// The visible text of an HTML fragment on one line.
pub(super) fn plain(html: &str) -> String {
    let document = parse::parse(html, false);
    let mut text = String::new();
    let mut index = 1;
    while let Some(node) = document.nodes.get(index) {
        if node.flags & (parse::HIDDEN | parse::DROPPED) != 0 {
            index = node.end as usize;
            continue;
        }
        if node.tag == tag::Tag::Text {
            text.push_str(document.str(node.value));
        }
        text.push(' ');
        index += 1;
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
