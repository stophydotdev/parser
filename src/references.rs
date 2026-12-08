use std::collections::HashSet;

use crate::{ExtractedPage, Image, Link};

/// Lists the links and images the pages' Markdown writes, each address once, in order. Every
/// reader writes them as `[text](address)` and `![alt](address)`, with brackets in the text
/// escaped and parentheses in the address percent-encoded, so they read back without a full
/// Markdown parser. Code spans and fenced code are skipped.
pub(crate) fn references(pages: &[ExtractedPage]) -> (Vec<Link>, Vec<Image>) {
    let mut found = Found::default();
    for page in pages {
        let mut fence: Option<&str> = None;
        for line in page.markdown.lines() {
            let trimmed = line.trim_start();
            let ticks = &trimmed[..trimmed.len() - trimmed.trim_start_matches('`').len()];
            match fence {
                Some(open) if ticks.len() >= open.len() => fence = None,
                Some(_) => {}
                None if ticks.len() >= 3 => fence = Some(ticks),
                None => found.scan(line),
            }
        }
    }
    (found.links, found.images)
}

#[derive(Default)]
struct Found {
    links: Vec<Link>,
    images: Vec<Image>,
    seen_links: HashSet<String>,
    seen_images: HashSet<String>,
}

impl Found {
    fn scan(&mut self, text: &str) {
        let mut rest = text;
        while let Some(at) = rest.find(['\\', '`', '[']) {
            let (before, from) = rest.split_at(at);
            rest = match from.as_bytes().first() {
                Some(b'\\') => from.get(2..).unwrap_or_default(),
                Some(b'`') => skip_code(from),
                _ => {
                    let image = before.ends_with('!') && !before.ends_with("\\!");
                    match bracketed(from) {
                        Some((inner, url, after)) => {
                            self.add(image, inner, url);
                            after
                        }
                        None => &from[1..],
                    }
                }
            };
        }
    }

    fn add(&mut self, image: bool, inner: &str, url: &str) {
        if image {
            if !url.is_empty() && self.seen_images.insert(url.to_owned()) {
                self.images.push(Image {
                    url: url.to_owned(),
                    alt: plain(inner),
                });
            }
            return;
        }
        let mut nested = Found::default();
        nested.scan(inner);
        for image in nested.images {
            if self.seen_images.insert(image.url.clone()) {
                self.images.push(image);
            }
        }
        if !url.is_empty() && self.seen_links.insert(url.to_owned()) {
            let text = plain(&without_images(inner));
            let text = if text.is_empty() { alts(inner) } else { text };
            self.links.push(Link {
                url: url.to_owned(),
                text,
            });
        }
    }
}

/// Splits `[inner](url)rest` at the bracket that closes the opening one.
fn bracketed(from: &str) -> Option<(&str, &str, &str)> {
    let mut depth = 0usize;
    let mut chars = from.char_indices();
    let close = loop {
        match chars.next()?.1 {
            '\\' => {
                chars.next();
            }
            '[' => depth += 1,
            ']' if depth == 1 => break chars.offset() - 1,
            ']' => depth -= 1,
            _ => {}
        }
    };
    let destination = from.get(close + 1..)?.strip_prefix('(')?;
    let end = destination.find(')')?;
    Some((
        &from[1..close],
        &destination[..end],
        &destination[end + 1..],
    ))
}

fn skip_code(from: &str) -> &str {
    let run = from.len() - from.trim_start_matches('`').len();
    let fence = &from[..run];
    from[run..]
        .find(fence)
        .map_or(&from[run..], |end| &from[run + end + run..])
}

fn without_images(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("![") {
        out.push_str(&rest[..at]);
        rest = if let Some((_, _, after)) = bracketed(&rest[at + 1..]) {
            after
        } else {
            out.push_str("![");
            &rest[at + 2..]
        };
    }
    out.push_str(rest);
    out
}

fn alts(text: &str) -> String {
    let mut nested = Found::default();
    nested.scan(text);
    let alts: Vec<String> = nested.images.into_iter().map(|image| image.alt).collect();
    alts.join(" ").trim().to_owned()
}

/// The text a reader sees: escapes resolved and `*`, `~~` and backtick markers dropped. Writers
/// escape literal `*` and backticks; `_` stays, since it is far more often literal than emphasis.
fn plain(markdown: &str) -> String {
    let mut text = String::new();
    let mut chars = markdown.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => text.extend(chars.next()),
            '~' if chars.peek() == Some(&'~') => {
                chars.next();
            }
            '*' | '`' => {}
            _ => text.push(ch),
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    type Pairs = Vec<(String, String)>;

    fn found(markdown: &str) -> (Pairs, Pairs) {
        let (links, images) = references(&[ExtractedPage::new(1, markdown.to_owned())]);
        (
            links
                .into_iter()
                .map(|link| (link.url, link.text))
                .collect(),
            images
                .into_iter()
                .map(|image| (image.url, image.alt))
                .collect(),
        )
    }

    fn pairs(items: &[(&str, &str)]) -> Pairs {
        items
            .iter()
            .map(|&(a, b)| (a.to_owned(), b.to_owned()))
            .collect()
    }

    #[test]
    fn reads_links_and_images_once_each() {
        let (links, images) = found(
            "See [the **docs**](https://a.example/d) and [again](https://a.example/d).\n\n\
             | [x \\[1\\]](/x%28y%29) | ![A *chart*](c.png) |\n\n\
             [![Logo](/logo.png)](https://b.example/) ![](c.png) ![no address]() \
             [@a_b ~~old~~ 5~6](/u)",
        );
        assert_eq!(
            links,
            pairs(&[
                ("https://a.example/d", "the docs"),
                ("/x%28y%29", "x [1]"),
                ("https://b.example/", "Logo"),
                ("/u", "@a_b old 5~6"),
            ])
        );
        assert_eq!(
            images,
            pairs(&[("c.png", "A chart"), ("/logo.png", "Logo")])
        );
    }

    #[test]
    fn skips_code_and_escaped_brackets() {
        let (links, images) =
            found("`[a](b)` \\[c](d) ``x `[e](f)` y``\n\n```md\n[g](h)\n![i](j)\n```\n\n[k](l)");
        assert_eq!(links, pairs(&[("l", "k")]));
        assert!(images.is_empty());
    }
}
