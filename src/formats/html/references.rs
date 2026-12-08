use std::collections::HashSet;

use super::content::Selection;
use super::parse::{DROPPED, Document, HIDDEN, SPACE};
use super::tag::Tag;
use super::url;
use crate::{Image, Link};

/// Whether a link's `href` leads somewhere the Markdown can point: not empty, not a jump
/// within the page, and not a scheme that runs code.
pub(in crate::formats) fn is_followable(href: &str) -> bool {
    let compact: String = href
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        .take(11)
        .collect::<String>()
        .to_ascii_lowercase();
    !href.is_empty()
        && !href.starts_with('#')
        && !["javascript:", "vbscript:", "data:"]
            .iter()
            .any(|scheme| compact.starts_with(scheme))
}

/// Whether an image's source can be written as an address: not empty and not inline data.
pub(super) fn is_addressable(source: &str) -> bool {
    !source.is_empty() && !source.starts_with("data:")
}

/// Lists the links and images of the selected content that the Markdown writes, once per
/// resolved address.
pub(super) fn references(
    document: &Document,
    selection: &Selection,
    base: Option<&str>,
) -> (Vec<Link>, Vec<Image>) {
    let mut links = Vec::new();
    let mut images = Vec::new();
    let mut seen_links = HashSet::new();
    let mut seen_images = HashSet::new();
    for &root in &selection.roots {
        let root = root as usize;
        let mut index = if root == 0 { 1 } else { root };
        let end = document.nodes[root].end as usize;
        while index < end {
            let node = document.nodes[index];
            if skipped(document, selection, index) {
                index = node.end as usize;
                continue;
            }
            match node.tag {
                Tag::A => {
                    let href = document.str(node.value).trim();
                    if is_followable(href) {
                        let url = url::resolve(base, href);
                        if seen_links.insert(url.clone()) {
                            let text = text(document, selection, index);
                            links.push(Link { url, text });
                        }
                    }
                }
                Tag::Img => {
                    let source = document.str(node.value).trim();
                    if is_addressable(source) {
                        let url = url::resolve(base, source);
                        if seen_images.insert(url.clone()) {
                            let alt = collapse(document.str(node.label));
                            images.push(Image { url, alt });
                        }
                    }
                }
                _ => {}
            }
            index += 1;
        }
    }
    (links, images)
}

fn skipped(document: &Document, selection: &Selection, index: usize) -> bool {
    selection.removed[index] || document.nodes[index].flags & (HIDDEN | DROPPED) != 0
}

/// The visible text of a link, or the alternative text of its images when it has none.
fn text(document: &Document, selection: &Selection, link: usize) -> String {
    let mut text = String::new();
    let mut alt = String::new();
    let end = document.nodes[link].end as usize;
    let mut index = link + 1;
    while index < end {
        let node = document.nodes[index];
        if skipped(document, selection, index) {
            index = node.end as usize;
            continue;
        }
        match node.tag {
            Tag::Text if node.flags & SPACE != 0 => text.push(' '),
            Tag::Text => text.push_str(document.str(node.value)),
            Tag::Img => {
                alt.push(' ');
                alt.push_str(document.str(node.label));
            }
            tag if tag.is_block() => text.push(' '),
            _ => {}
        }
        index += 1;
    }
    let text = collapse(&text);
    if text.is_empty() {
        collapse(&alt)
    } else {
        text
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn lists_each_address_once_with_its_text() {
        let html = "<p><a href='/a'>First <b>link</b></a> <a href='#top'>top</a> \
                    <a href='javascript:void(0)'>js</a> <a href='/a'>again</a> \
                    <a href='https://x.example/'><img src='/logo.png' alt='Logo'></a> \
                    <img src='data:image/png;base64,AA' alt='inline'> \
                    <span hidden><a href='/hidden'>no</a></span></p>";
        let document = parse(html, false);
        let (links, images) = references(
            &document,
            &Selection::whole(&document),
            Some("https://site.example/dir/"),
        );
        assert_eq!(
            links,
            [
                Link {
                    url: "https://site.example/a".into(),
                    text: "First link".into(),
                },
                Link {
                    url: "https://x.example/".into(),
                    text: "Logo".into(),
                },
            ]
        );
        assert_eq!(
            images,
            [Image {
                url: "https://site.example/logo.png".into(),
                alt: "Logo".into(),
            }]
        );
    }
}
