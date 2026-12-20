use std::collections::HashSet;

use super::parse::{DROPPED, Document, HIDDEN, SPACE, parse};
use super::references::is_followable;
use super::tag::Tag;
use super::url;
use crate::{PageLink, PageReferences, ParseError};

/// Every `<a href>` and `<area href>` on a web page, for following links as a crawler does,
/// whether or not they are in the main content. Each comes back once, in page order, resolved
/// against the page's `<base href>` and then `base_url`, without its `#fragment`. Jumps within
/// the page and `javascript:` links are left out. Raw HTTP responses and compressed bodies are
/// decoded first.
pub fn page_links(bytes: &[u8], base_url: Option<&str>) -> Result<Vec<String>, ParseError> {
    addresses(bytes, base_url, is_link)
}

/// Every image on a web page, whether or not it is in the main content: the source the
/// Markdown would use (the widest `srcset` candidate, then a lazy-loading `data-src`, then
/// `src`). Each comes back once, in page order, resolved like [`page_links`] and without its `#fragment`. Inline
/// `data:` images are left out.
pub fn page_images(bytes: &[u8], base_url: Option<&str>) -> Result<Vec<String>, ParseError> {
    addresses(bytes, base_url, |tag| tag == Tag::Img)
}

fn addresses(
    bytes: &[u8],
    base_url: Option<&str>,
    wanted: impl Fn(Tag) -> bool,
) -> Result<Vec<String>, ParseError> {
    let body = crate::decode::body(bytes)?;
    let html = crate::decode::html_text(&body.bytes, body.content_type);
    let document = parse(&html, false)?;
    let base = base(&document, base_url);
    Ok(unique(&document, base.as_deref(), wanted)
        .map(|(_, url)| url)
        .collect())
}

fn is_link(tag: Tag) -> bool {
    matches!(tag, Tag::A | Tag::Area)
}

pub(super) fn references(document: &Document, base: Option<&str>) -> PageReferences {
    let links = unique(document, base, is_link)
        .map(|(index, url)| PageLink {
            url,
            text: anchor_text(document, index),
            rel: document.str(document.nodes[index].label).to_owned(),
        })
        .collect();
    let images = unique(document, base, |tag| tag == Tag::Img)
        .map(|(_, url)| url)
        .collect();
    PageReferences { links, images }
}

fn anchor_text(document: &Document, index: usize) -> String {
    let mut text = String::new();
    let mut at = index + 1;
    while at < document.nodes[index].end as usize {
        let node = document.nodes[at];
        if node.flags & (HIDDEN | DROPPED) != 0 || node.tag == Tag::A {
            at = node.end as usize;
            continue;
        }
        match node.tag {
            Tag::Text if node.flags & SPACE == 0 => text.push_str(document.str(node.value)),
            Tag::Img => text.push_str(document.str(node.label)),
            Tag::Text | Tag::Br => text.push(' '),
            _ => {}
        }
        at += 1;
    }
    let mut collapsed = String::new();
    for word in text.split_whitespace() {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }
    collapsed
}

fn unique(
    document: &Document,
    base: Option<&str>,
    wanted: impl Fn(Tag) -> bool,
) -> impl Iterator<Item = (usize, String)> {
    let mut seen = HashSet::new();
    document
        .nodes
        .iter()
        .enumerate()
        .filter_map(move |(index, node)| {
            if !wanted(node.tag) {
                return None;
            }
            let value = document.str(node.value).trim();
            if !is_followable(value) {
                return None;
            }
            let mut address = url::resolve(base, value);
            if let Some(fragment) = address.find('#') {
                address.truncate(fragment);
            }
            (is_followable(&address) && seen.insert(address.clone())).then_some((index, address))
        })
}

/// The bytes a base address may add across a page's links, images and head tags. Each
/// resolved reference repeats the base, so a long base on a page of many links would otherwise
/// grow the output by their product.
const MAX_RESOLVED_BYTES: usize = 32 << 20;

/// The address relative references resolve against: `<base href>`, itself resolved against
/// `base_url`, or `base_url`. None when repeating it for every reference on the page would add
/// more than [`MAX_RESOLVED_BYTES`], so references stay as the page writes them.
pub(super) fn base(document: &Document, base_url: Option<&str>) -> Option<String> {
    let declared = document.str(document.base).trim();
    let base = if declared.is_empty() {
        base_url.map(str::to_owned)
    } else {
        Some(url::resolve(base_url, declared))
    }?;
    let references = document
        .nodes
        .iter()
        .filter(|node| matches!(node.tag, Tag::A | Tag::Area | Tag::Img))
        .count()
        + document.meta.len()
        + document.head_links.len()
        + document.alternates.len();
    (base.len().saturating_mul(references) <= MAX_RESOLVED_BYTES).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_that_runs_code_resolves_nothing() {
        let html = b"<base href='javascript:alert(1)//'><a href='next'>Next</a>";
        assert!(page_links(html, None).unwrap().is_empty());
    }

    #[test]
    fn lists_every_link_once_resolved_without_fragments() {
        let html = "<html><head><base href='/docs/'></head><body><nav><a href='/'>Home</a>\
                    <a href='#top'>Top</a></nav><main><a href='guide#install'>Guide</a>\
                    <a href='guide'>Again</a><a href='javascript:void(0)'>Menu</a>\
                    <map><area href='https://other.example/map'></map>\
                    <a href='mailto:team@site.example'>Mail</a></main></body></html>";
        assert_eq!(
            page_links(html.as_bytes(), Some("https://site.example/a/b")).unwrap(),
            [
                "https://site.example/",
                "https://site.example/docs/guide",
                "https://other.example/map",
                "mailto:team@site.example",
            ]
        );
    }

    #[test]
    fn lists_every_image_once_with_the_source_markdown_uses() {
        let html = "<html><head><base href='/img/'></head><body><header><img src='logo.png'>\
                    <nav><img src='menu.svg'></nav></header>\
                    <main><img src='data:,' data-src='lazy.png'>\
                    <img src='small.png' srcset='small.png 300w, large.png 1200w'>\
                    <img src='logo.png'><img src='data:image/png;base64,AAAA'></main>\
                    <footer><img src='badge.png'></footer></body></html>";
        assert_eq!(
            page_images(html.as_bytes(), Some("https://site.example/a")).unwrap(),
            [
                "https://site.example/img/logo.png",
                "https://site.example/img/menu.svg",
                "https://site.example/img/lazy.png",
                "https://site.example/img/large.png",
                "https://site.example/img/badge.png",
            ]
        );
    }
}
