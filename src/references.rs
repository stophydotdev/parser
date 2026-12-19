use std::collections::HashSet;

use crate::{Image, Link, Page};

/// Link labels nested deeper than this read as plain text, so a line of thousands of nested
/// brackets costs time in proportion to its length and never exhausts the stack.
const MAX_NESTING: usize = 16;

/// Lists the links and images the pages' Markdown writes, each address once, in order. Every
/// reader writes them as `[text](address)` and `![alt](address)`, with brackets in the text
/// escaped and parentheses in the address percent-encoded, so they read back without a full
/// Markdown parser. Code spans and fenced code are skipped.
pub(crate) fn references(pages: &[Page]) -> (Vec<Link>, Vec<Image>) {
    let mut found = Found::default();
    let mut brackets = Brackets::default();
    for page in pages {
        let mut fence: Option<&str> = None;
        for line in page.markdown.lines() {
            let trimmed = line.trim_start();
            let ticks = &trimmed[..trimmed.len() - trimmed.trim_start_matches('`').len()];
            match fence {
                Some(open) if ticks.len() >= open.len() => fence = None,
                None if ticks.len() >= 3 => fence = Some(ticks),
                None if line.contains('[') => {
                    brackets.index(line);
                    found.scan(line, &brackets);
                }
                _ => {}
            }
        }
    }
    (found.links, found.images)
}

/// Where each `[` of one line closes and where its `)`s sit, found in a single pass. Text given
/// to [`Brackets::split`] must be a slice of the line last given to [`Brackets::index`].
#[derive(Default)]
struct Brackets {
    line: usize,
    open: Vec<usize>,
    closes: Vec<(usize, usize)>,
    parens: Vec<usize>,
}

impl Brackets {
    fn index(&mut self, line: &str) {
        self.line = line.as_ptr().addr();
        self.open.clear();
        self.closes.clear();
        self.parens.clear();
        let mut chars = line.char_indices();
        while let Some((at, ch)) = chars.next() {
            match ch {
                '\\' => {
                    if let Some((escaped, ')')) = chars.next() {
                        self.parens.push(escaped);
                    }
                }
                '[' => self.open.push(at),
                ']' => self.closes.extend(self.open.pop().map(|from| (from, at))),
                ')' => self.parens.push(at),
                _ => {}
            }
        }
        self.closes.sort_unstable();
    }

    /// Splits `[inner](url)rest` at the bracket that closes the opening one.
    fn split<'t>(&self, from: &'t str) -> Option<(&'t str, &'t str, &'t str)> {
        let open = from.as_ptr().addr().checked_sub(self.line)?;
        let found = self
            .closes
            .binary_search_by_key(&open, |&(at, _)| at)
            .ok()?;
        let close = self.closes[found].1 - open;
        let destination = from.get(close + 1..)?.strip_prefix('(')?;
        let start = open + close + 2;
        let paren = self.parens[self.parens.partition_point(|&at| at < start)..].first()?;
        let end = paren - start;
        Some((
            &from[1..close],
            destination.get(..end)?,
            destination.get(end + 1..)?,
        ))
    }
}

#[derive(Default)]
struct Found {
    links: Vec<Link>,
    images: Vec<Image>,
    seen_links: HashSet<String>,
    seen_images: HashSet<String>,
    depth: usize,
}

impl Found {
    fn scan(&mut self, text: &str, brackets: &Brackets) {
        let mut rest = text;
        while let Some(at) = rest.find(['\\', '`', '[']) {
            let (before, from) = rest.split_at(at);
            rest = match from.as_bytes().first() {
                Some(b'\\') => from.get(2..).unwrap_or_default(),
                Some(b'`') => skip_code(from),
                _ => {
                    let image = before.ends_with('!') && !before.ends_with("\\!");
                    match brackets.split(from) {
                        Some((inner, url, after)) => {
                            self.add(image, inner, url, brackets);
                            after
                        }
                        None => &from[1..],
                    }
                }
            };
        }
    }

    fn add(&mut self, image: bool, inner: &str, url: &str, brackets: &Brackets) {
        if image {
            if !url.is_empty() && self.seen_images.insert(url.to_owned()) {
                self.images.push(Image {
                    url: url.to_owned(),
                    alt: plain(inner),
                });
            }
            return;
        }
        let mut nested = Found {
            depth: self.depth + 1,
            ..Found::default()
        };
        if nested.depth <= MAX_NESTING {
            nested.scan(inner, brackets);
        }
        let link = (!url.is_empty() && self.seen_links.insert(url.to_owned())).then(|| {
            let text = plain(&without_images(inner, brackets));
            if text.is_empty() {
                let alts: Vec<&str> = nested
                    .images
                    .iter()
                    .map(|image| image.alt.as_str())
                    .collect();
                alts.join(" ").trim().to_owned()
            } else {
                text
            }
        });
        for image in nested.images {
            if self.seen_images.insert(image.url.clone()) {
                self.images.push(image);
            }
        }
        self.links.extend(link.map(|text| Link {
            url: url.to_owned(),
            text,
        }));
    }
}

fn skip_code(from: &str) -> &str {
    let run = from.len() - from.trim_start_matches('`').len();
    let fence = &from[..run];
    from[run..]
        .find(fence)
        .map_or(&from[run..], |end| &from[run + end + run..])
}

fn without_images(text: &str, brackets: &Brackets) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("![") {
        out.push_str(&rest[..at]);
        rest = if let Some((_, _, after)) = brackets.split(&rest[at + 1..]) {
            after
        } else {
            out.push_str("![");
            &rest[at + 2..]
        };
    }
    out.push_str(rest);
    out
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
        let (links, images) = references(&[Page::new(1, markdown.to_owned())]);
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
