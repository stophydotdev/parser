mod area;
mod attributes;
mod classify;
mod clean;
mod content;
mod css;
mod forum;
mod kind;
mod lead;
mod line_start;
mod links;
mod listing;
mod markdown;
mod metadata;
mod notice;
mod parse;
mod product;
mod recovered;
mod references;
mod related;
mod section;
mod selector;
mod shell;
mod srcset;
mod table;
mod tag;
mod url;

pub use links::{page_images, page_links};
pub(super) use references::is_followable;
use selector::Selectors;

use crate::model::Block;
use crate::{
    Document, Images, OutputFormat, Page, ParseError, ParseOptions, Render, decode, render,
};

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
        images,
        max_output_bytes,
        attributes,
        stop,
        ..
    } = options;
    let stop = stop.as_ref();
    super::wanted(pages, 1)?;
    let include = Selectors::parse(&include_tags)?;
    let exclude = Selectors::parse(&exclude_tags)?;
    let queries = attributes::Queries::parse(attributes)?;
    let budget = Budget(max_output_bytes);
    let html = decode::html_text(bytes, content_type);
    budget.check(html.len())?;
    let record = !include.is_empty() || !exclude.is_empty() || !queries.is_empty();
    let mut document = parse::parse(&html, record)?;
    if only_main_content && include.is_empty() {
        notice::drop_all(&mut document);
    }
    let document = document;
    crate::stop::check(stop)?;
    budget.check(tree_bytes(&document))?;
    let family = record.then(|| css::Family::of(&document));
    let base = links::base(&document, base_url.as_deref());
    let base = base.as_deref();
    let items = metadata::linked_items(&document);
    let metadata = metadata::metadata(&document, base, &items);
    let mut selection = match &family {
        Some(family) if !include.is_empty() => {
            selector::selection(&document, &include.matches(&document, family, stop)?)
        }
        _ if !only_main_content => content::Selection::whole(&document),
        _ => {
            let addresses = [base_url.as_deref(), metadata.canonical_url.as_deref()];
            let kind = kind::Kind::of(&document, &items, &addresses);
            content::select(&document, &content::stats(&document), kind)
        }
    };
    if let Some(family) = family.as_ref().filter(|_| !exclude.is_empty()) {
        for (removed, excluded) in selection
            .removed
            .iter_mut()
            .zip(exclude.matches(&document, family, stop)?)
        {
            *removed |= excluded;
        }
    }
    let found = family
        .as_ref()
        .filter(|_| !queries.is_empty())
        .map(|family| queries.read(&document, family, &selection, stop))
        .transpose()?
        .unwrap_or_default();
    crate::stop::check(stop)?;
    let visible = shell::visible_chars(&document);
    let recovered = (visible == 0 && include.is_empty())
        .then(|| recovered::article(&items))
        .flatten();
    let recovered = recovered
        .map(|html| parse::parse(&html, false))
        .transpose()?;
    let (source, selection) = match &recovered {
        Some(article) => (article, content::Selection::whole(article)),
        None => (&document, selection),
    };
    let headings = if include.is_empty() {
        markdown::Headings::DropEmpty
    } else {
        markdown::Headings::Keep
    };
    let markdown = render::markdown(&markdown::blocks(
        source,
        &selection.roots,
        &selection.removed,
        base,
        headings,
        images,
    )?)?;
    budget.check(markdown.len())?;
    let mut page = Page::new(1, markdown);
    let short_shell =
        document.app_shell && include.is_empty() && exclude.is_empty() && visible <= shell::SHORT;
    if document.scripts && recovered.is_none() && (visible == 0 || short_shell) {
        page.render = Render::Needed;
    }
    if formats.contains(&OutputFormat::Html) {
        let cleaned = clean::html(source, &selection, base);
        budget.check(page.markdown.len() + cleaned.len())?;
        page.html = Some(cleaned);
    }
    if formats.contains(&OutputFormat::RawHtml) {
        budget
            .check(page.markdown.len() + page.html.as_ref().map_or(0, String::len) + html.len())?;
        page.raw_html = Some(html.into_owned());
    }
    let references = if formats.contains(&OutputFormat::PageReferences) {
        let used = page.markdown.len()
            + page.html.as_ref().map_or(0, String::len)
            + page.raw_html.as_ref().map_or(0, String::len)
            + found
                .iter()
                .flat_map(|attrs| &attrs.values)
                .map(String::len)
                .sum::<usize>();
        budget.check(used)?;
        Some(links::references(&document, base, budget, used, stop)?)
    } else {
        None
    };
    let mut extracted = Document::new(1, vec![page]);
    extracted.page_references = references;
    extracted.metadata = metadata;
    extracted.attributes = found;
    Ok(extracted)
}

/// [`ParseOptions::max_output_bytes`], checked as each part of the work comes to exist.
#[derive(Clone, Copy)]
struct Budget(Option<usize>);

impl Budget {
    fn check(self, bytes: usize) -> Result<(), ParseError> {
        match self.0 {
            Some(max_output_bytes) if bytes > max_output_bytes => {
                Err(ParseError::OutputTooLarge { max_output_bytes })
            }
            _ => Ok(()),
        }
    }
}

/// The memory a parsed page holds: its nodes, its text, and any recorded attributes.
fn tree_bytes(document: &parse::Document) -> usize {
    use std::mem::size_of;
    document.nodes.len() * size_of::<parse::Node>()
        + document.text.len()
        + document.attributes.len() * size_of::<(parse::Span, parse::Span)>()
        + document.attribute_ranges.len() * size_of::<(u32, u32)>()
}

/// Converts an HTML fragment, such as a feed item's body, to blocks.
pub(super) fn fragment(html: &str) -> Result<Vec<Block>, ParseError> {
    let document = parse::parse(html, false)?;
    let selection = content::Selection::whole(&document);
    markdown::blocks(
        &document,
        &selection.roots,
        &selection.removed,
        None,
        markdown::Headings::Keep,
        Images::Link,
    )
}

/// The visible text of an HTML fragment on one line.
pub(super) fn plain(html: &str) -> Result<String, ParseError> {
    let document = parse::parse(html, false)?;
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
    Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
}
