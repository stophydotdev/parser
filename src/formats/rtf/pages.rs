use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use crate::model::{Block, ListItem};

/// Indents closer than this, in twips, are one nesting level.
const INDENT_STEP: i32 = 120;
const MAX_LIST_DEPTH: u8 = 8;

/// Content in reading order, before it is grouped into pages.
#[derive(Debug)]
pub(super) enum Mark {
    Paragraph(String),
    Heading(u8, String),
    Table(Vec<Vec<String>>),
    /// A list item and its left indent.
    Item(ListItem, i32),
    /// A footnote definition, written at the end of its page.
    Note(String),
    PageBreak,
    /// A short body paragraph that becomes a heading if its font is larger than body text.
    Candidate {
        size: u16,
        heading: String,
        paragraph: String,
    },
}

/// Groups marks into pages: lists gather their items and footnotes close their page.
///
/// Candidates set in a font larger than body text become headings. Their level is the
/// shallowest styled heading level whose font is no larger, or their size rank when the
/// document has no styled headings. A document title shifts every heading one level down.
pub(super) fn paginate(
    marks: Vec<Mark>,
    endnotes: Vec<String>,
    title: bool,
    sizes: &HashMap<u16, usize>,
    heading_sizes: &BTreeMap<u8, u16>,
) -> Vec<Vec<Block>> {
    let body = sizes
        .iter()
        .max_by_key(|(size, count)| (**count, Reverse(**size)))
        .map(|(size, _)| u32::from(*size));
    let large = |size: u16| body.is_some_and(|body| u32::from(size) * 100 >= body * 115);
    let mut ranked: Vec<u16> = marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Candidate { size, .. } if large(*size) => Some(*size),
            _ => None,
        })
        .collect();
    ranked.sort_unstable_by_key(|size| Reverse(*size));
    ranked.dedup();
    let level = |size: u16| match heading_sizes.keys().max() {
        Some(deepest) => heading_sizes
            .iter()
            .filter(|(_, styled)| **styled <= size)
            .map(|(level, _)| *level)
            .min()
            .unwrap_or(deepest + 1),
        None => ranked
            .iter()
            .position(|ranked| *ranked == size)
            .map_or(1, |rank| u8::try_from(rank + 1).unwrap_or(6)),
    };
    let shifted = |level: u8, text| Block::Heading {
        level: (level.min(6) + u8::from(title)).min(6),
        text,
    };
    let mut pages = Vec::new();
    let mut page = Page::default();
    for mark in marks {
        let block = match mark {
            Mark::Candidate { size, heading, .. } if large(size) => shifted(level(size), heading),
            Mark::Heading(level, text) => shifted(level, text),
            Mark::Paragraph(text)
            | Mark::Candidate {
                paragraph: text, ..
            } => Block::Paragraph(text),
            Mark::Table(rows) => Block::Table(rows),
            Mark::Item(item, indent) => {
                page.items.push((item, indent));
                continue;
            }
            Mark::Note(note) => {
                page.notes.push(Block::Paragraph(note));
                continue;
            }
            Mark::PageBreak => {
                pages.push(page.finish());
                continue;
            }
        };
        page.flush_list();
        page.blocks.push(block);
    }
    let mut last = page.finish();
    last.extend(endnotes.into_iter().map(Block::Paragraph));
    pages.push(last);
    pages
}

#[derive(Default)]
struct Page {
    blocks: Vec<Block>,
    items: Vec<(ListItem, i32)>,
    notes: Vec<Block>,
}

impl Page {
    /// Writes the pending list items as one list. Items nest by their indent when the list
    /// has several, since Word can nest one list's items under another's by indent alone.
    fn flush_list(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let mut indents: Vec<i32> = self.items.iter().map(|(_, indent)| *indent).collect();
        indents.sort_unstable();
        indents.dedup_by(|indent, kept| indent.saturating_sub(*kept) < INDENT_STEP);
        let items = self.items.drain(..).map(|(mut item, indent)| {
            if indents.len() > 1 {
                let rank = indents
                    .partition_point(|kept| *kept <= indent)
                    .saturating_sub(1);
                item.depth = u8::try_from(rank).unwrap_or(u8::MAX).min(MAX_LIST_DEPTH);
            }
            item
        });
        self.blocks.push(Block::List(items.collect()));
    }

    fn finish(&mut self) -> Vec<Block> {
        self.flush_list();
        let mut blocks = std::mem::take(&mut self.blocks);
        blocks.append(&mut self.notes);
        blocks
    }
}

/// Joins nested content, such as a table cell or a footnote, into one line of inline Markdown.
pub(super) fn flatten(marks: Vec<Mark>) -> String {
    let mut parts = Vec::new();
    for mark in marks {
        match mark {
            Mark::Paragraph(text)
            | Mark::Heading(_, text)
            | Mark::Candidate {
                paragraph: text, ..
            } => {
                parts.push(text);
            }
            Mark::Table(rows) => parts.extend(rows.into_iter().map(|row| {
                let cells: Vec<String> = row.into_iter().filter(|cell| !cell.is_empty()).collect();
                cells.join(" ")
            })),
            Mark::Item(item, _) => {
                parts.push(format!(
                    "{} {}",
                    item.label.as_deref().unwrap_or("•"),
                    item.text
                ));
            }
            Mark::Note(_) | Mark::PageBreak => {}
        }
    }
    parts.join(" ").replace('\n', " ")
}

pub(in crate::formats) fn is_heading_like(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() <= 100
        && text.chars().any(char::is_alphabetic)
        && !text.ends_with(['.', ',', ';', ':', '!', '。', '，', '；', '：', '！'])
}
