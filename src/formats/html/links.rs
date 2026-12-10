use std::collections::HashSet;

use super::parse::{Document, parse};
use super::references::is_followable;
use super::tag::Tag;
use super::url;
use crate::ParseError;

/// Every `<a href>` and `<area href>` on a web page, for following links as a crawler does,
/// whether or not they are in the main content. Each comes back once, in page order, resolved
/// against the page's `<base href>` and then `base_url`, without its `#fragment`. Jumps within
/// the page and `javascript:` links are left out. Raw HTTP responses and compressed bodies are
/// decoded first.
pub fn page_links(bytes: &[u8], base_url: Option<&str>) -> Result<Vec<String>, ParseError> {
    let body = crate::decode::body(bytes)?;
    let html = crate::decode::html_text(&body.bytes, body.content_type);
    let document = parse(&html, false);
    let base = base(&document, base_url);
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    for node in &document.nodes {
        if !matches!(node.tag, Tag::A | Tag::Area) {
            continue;
        }
        let href = document.str(node.value).trim();
        if !is_followable(href) {
            continue;
        }
        let mut link = url::resolve(base.as_deref(), href);
        if let Some(fragment) = link.find('#') {
            link.truncate(fragment);
        }
        if is_followable(&link) && seen.insert(link.clone()) {
            links.push(link);
        }
    }
    Ok(links)
}

/// The address relative references resolve against: `<base href>`, itself resolved against
/// `base_url`, or `base_url`.
pub(super) fn base(document: &Document, base_url: Option<&str>) -> Option<String> {
    let declared = document.str(document.base).trim();
    if declared.is_empty() {
        base_url.map(str::to_owned)
    } else {
        Some(url::resolve(base_url, declared))
    }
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
}
