mod parse;

use parse::{Document, Entry, Feed, Sitemap};
use quick_xml::reader::Reader;

use super::{html, text};
use crate::model::Block;
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, Metadata, render};

/// Bytes at the start of a document that may hold the root element.
const SNIFF_BYTES: usize = 16 << 10;

/// Whether the bytes open with an RSS, Atom or sitemap root element.
pub(super) fn detect(bytes: &[u8]) -> bool {
    let head = text::without_bom(&bytes[..bytes.len().min(SNIFF_BYTES)]);
    let head = text::decode(&head);
    parse::open(&mut Reader::from_str(&head)).is_some()
}

/// Converts an RSS, Atom or sitemap document to one page of Markdown.
pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages, .. } = options;
    super::wanted(pages, 1)?;
    let bytes = text::without_bom(bytes);
    let document = parse::parse(&text::decode(&bytes)).ok_or(ExtractError::InvalidFeed)?;
    let (blocks, metadata) = match document {
        Document::Feed(feed) => (feed_blocks(&feed), feed_metadata(&feed)),
        Document::Sitemap(sitemap) => (sitemap_blocks(&sitemap), Metadata::default()),
    };
    let mut extracted =
        ExtractedDocument::new(1, vec![ExtractedPage::new(1, render::markdown(&blocks))]);
    extracted.metadata = metadata;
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

fn feed_blocks(feed: &Feed) -> Vec<Block> {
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
            blocks.extend(html::fragment(body).into_iter().map(|block| match block {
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
    blocks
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
    type Field = fn(&Entry) -> &str;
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
            *index == 0 || sitemap.entries.iter().any(|e| !field(e).is_empty())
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
    if !sitemap.entries.is_empty() {
        let mut rows = vec![shown.iter().map(|(name, _)| (*name).to_owned()).collect()];
        rows.extend(sitemap.entries.iter().map(|entry| {
            shown
                .iter()
                .map(|(_, field)| field(entry).to_owned())
                .collect()
        }));
        blocks.push(Block::Table(rows));
    }
    blocks
}
