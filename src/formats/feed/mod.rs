mod entries;
mod parse;

use parse::{Feed, FeedFile, Location, Sitemap};
use quick_xml::reader::Reader;

use super::{html, text};
use crate::model::Block;
use crate::{Document, Metadata, Page, ParseError, ParseOptions, Stop, render};

/// Bytes at the start of a document that may hold the root element.
const SNIFF_BYTES: usize = 16 << 10;

/// Whether the bytes open with an RSS, Atom or sitemap root element.
pub(super) fn detect(bytes: &[u8]) -> bool {
    let head = text::without_bom(&bytes[..bytes.len().min(SNIFF_BYTES)]);
    let head = text::decode(&head);
    parse::open(&mut Reader::from_str(&head)).is_some()
}

/// Converts an RSS, Atom or sitemap document to one page of Markdown, and lists its items or
/// addresses as [`crate::Entry`] values.
pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages, stop, .. } = options;
    super::wanted(pages, 1)?;
    let bytes = text::without_bom(bytes);
    let document = parse::parse(&text::decode(&bytes), stop.as_ref())?;
    let mut extracted = Document::new(1, Vec::new());
    let blocks = match document {
        FeedFile::Feed(feed) => {
            extracted.metadata = feed_metadata(&feed);
            extracted.entries = entries::feed(&feed);
            extracted.truncated = feed.truncated;
            feed_blocks(&feed, stop.as_ref())?
        }
        FeedFile::Sitemap(sitemap) => {
            extracted.entries = entries::sitemap(&sitemap);
            extracted.truncated = sitemap.truncated;
            sitemap_blocks(&sitemap)
        }
    };
    extracted
        .pages
        .push(Page::new(1, render::markdown(&blocks)?));
    Ok(extracted)
}

fn feed_metadata(feed: &Feed) -> Metadata {
    let present = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    Metadata {
        title: present(&feed.title),
        description: present(&feed.description),
        canonical_url: present(&feed.link),
        ..Metadata::default()
    }
}

fn feed_blocks(feed: &Feed, stop: Option<&Stop>) -> Result<Vec<Block>, ParseError> {
    let title = if feed.title.is_empty() {
        "Untitled feed"
    } else {
        &feed.title
    };
    let mut blocks = vec![Block::Heading {
        level: 1,
        text: linked(title, &feed.link),
    }];
    if !feed.description.is_empty() && feed.description != feed.title {
        blocks.push(Block::Paragraph(feed.description.clone()));
    }
    for item in &feed.items {
        crate::stop::check(stop)?;
        let title = [&item.title, &item.link]
            .into_iter()
            .find(|text| !text.is_empty())
            .map_or("Untitled", String::as_str);
        blocks.push(Block::Heading {
            level: 2,
            text: linked(title, &item.link),
        });
        let details: Vec<&str> = [&item.date, &item.author]
            .into_iter()
            .filter(|text| !text.is_empty())
            .map(String::as_str)
            .collect();
        if !details.is_empty() {
            blocks.push(Block::Paragraph(details.join(" · ")));
        }
        let body = item.body.markup.trim();
        if item.body.html {
            blocks.extend(html::fragment(body)?.into_iter().map(|block| match block {
                Block::Heading { level, text } => Block::Heading {
                    level: (level + 2).min(6),
                    text,
                },
                block => block,
            }));
        } else if !body.is_empty() {
            blocks.push(Block::Paragraph(body.to_owned()));
        }
    }
    Ok(blocks)
}

fn linked(text: &str, url: &str) -> String {
    let url = url.trim();
    if url.is_empty() || !html::is_followable(url) {
        return text.to_owned();
    }
    let url = url
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29");
    format!("[{}]({url})", text.replace(['[', ']'], ""))
}

fn sitemap_blocks(sitemap: &Sitemap) -> Vec<Block> {
    type Field = fn(&Location) -> &str;
    let columns: [(&str, Field); 4] = [
        ("URL", |entry| &entry.loc),
        ("Last modified", |entry| &entry.lastmod),
        ("Change frequency", |entry| &entry.changefreq),
        ("Priority", |entry| &entry.priority),
    ];
    let shown: Vec<_> = columns
        .iter()
        .enumerate()
        .filter(|(index, (_, field))| {
            *index == 0 || sitemap.locations.iter().any(|e| !field(e).is_empty())
        })
        .map(|(_, column)| column)
        .collect();
    let heading = if sitemap.index {
        "Sitemap index"
    } else {
        "Sitemap"
    };
    let mut blocks = vec![Block::Heading {
        level: 1,
        text: heading.to_owned(),
    }];
    if !sitemap.locations.is_empty() {
        let mut rows = vec![shown.iter().map(|(name, _)| (*name).to_owned()).collect()];
        rows.extend(sitemap.locations.iter().map(|entry| {
            shown
                .iter()
                .map(|(_, field)| field(entry).to_owned())
                .collect()
        }));
        blocks.push(Block::Table(rows));
    }
    blocks
}
