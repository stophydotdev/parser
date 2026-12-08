use std::collections::{BTreeMap, HashMap};

use crate::model::{Block, ListItem};

/// Indents closer than this, in twips, are one nesting level.
const INDENT_STEP: i32 = 120;
const MAX_LIST_DEPTH: u8 = 8;

/// Content in reading order, before it is grouped into pages.
#[derive(Debug)]
pub(super) enum Mark {
    Block(Block),
    /// A list item and its left indent.
    Item(ListItem, i32),
    /// A footnote definition, written at the end of its page.
    Note(Block),
    PageBreak,
    /// A short body paragraph that becomes a heading if its font is larger than body text.
    Candidate {
        size: u16,
        heading: String,
        paragraph: String,
    },
}

/// Turns candidates set in a font larger than body text into headings. Their level is the
/// shallowest styled heading level whose font is no larger, or their size rank when the
/// document has no styled headings.
pub(super) fn promote(
    marks: &mut [Mark],
    sizes: &HashMap<u16, usize>,
    heading_sizes: &BTreeMap<u8, u16>,
) {
    let Some(body) = sizes
        .iter()
        .max_by_key(|(size, count)| (**count, std::cmp::Reverse(**size)))
        .map(|(size, _)| u32::from(*size))
    else {
        return;
    };
    let large = |size: u16| u32::from(size) * 100 >= body * 115;
    let mut ranked: Vec<u16> = marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Candidate { size, .. } if large(*size) => Some(*size),
            _ => None,
        })
        .collect();
    ranked.sort_unstable_by(|a, b| b.cmp(a));
    ranked.dedup();
    let deepest = heading_sizes.keys().max().copied();
    for mark in marks.iter_mut() {
        let Mark::Candidate {
            size,
            heading,
            paragraph,
        } = mark
        else {
            continue;
        };
        let block = if large(*size) {
            let level = match deepest {
                Some(deepest) => heading_sizes
                    .iter()
                    .filter(|(_, styled)| **styled <= *size)
                    .map(|(level, _)| *level)
                    .min()
                    .unwrap_or(deepest + 1),
                None => ranked
                    .iter()
                    .position(|ranked| ranked == size)
                    .map_or(1, |rank| u8::try_from(rank + 1).unwrap_or(6)),
            };
            Block::Heading {
                level: level.min(6),
                text: std::mem::take(heading),
            }
        } else {
            Block::Paragraph(std::mem::take(paragraph))
        };
        *mark = Mark::Block(block);
    }
}

/// Groups marks into pages: lists gather their items and footnotes close their page.
/// A document title shifts every heading one level down.
pub(super) fn paginate(marks: Vec<Mark>, endnotes: Vec<Block>, title: bool) -> Vec<Vec<Block>> {
    let mut pages = Vec::new();
    let mut page = Page::default();
    for mark in marks {
        match mark {
            Mark::Block(mut block) => {
                if let Block::Heading { level, .. } = &mut block
                    && title
                {
                    *level = (*level + 1).min(6);
                }
                page.flush_list();
                page.blocks.push(block);
            }
            Mark::Item(item, indent) => page.items.push((item, indent)),
            Mark::Note(note) => page.notes.push(note),
            Mark::PageBreak => pages.push(page.finish()),
            Mark::Candidate { paragraph, .. } => {
                page.flush_list();
                page.blocks.push(Block::Paragraph(paragraph));
            }
        }
    }
    let mut last = page.finish();
    last.extend(endnotes);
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
        let items = self
            .items
            .drain(..)
            .map(|(mut item, indent)| {
                if indents.len() > 1 {
                    let rank = indents
                        .partition_point(|kept| *kept <= indent)
                        .saturating_sub(1);
                    item.depth = u8::try_from(rank).unwrap_or(u8::MAX).min(MAX_LIST_DEPTH);
                }
                item
            })
            .collect();
        self.blocks.push(Block::List(items));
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
            Mark::Block(
                Block::Paragraph(text) | Block::Heading { text, .. } | Block::Code { text, .. },
            )
            | Mark::Candidate {
                paragraph: text, ..
            } => parts.push(text),
            Mark::Block(Block::Table(rows)) => parts.extend(rows.into_iter().map(|row| {
                row.into_iter()
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })),
            Mark::Block(Block::Grid(rows)) => parts.extend(rows.into_iter().map(|row| {
                row.into_iter()
                    .map(|cell| cell.text)
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })),
            Mark::Block(Block::Quote(blocks)) => parts.push(crate::render::markdown(&blocks)),
            Mark::Block(Block::List(items)) => {
                parts.extend(items.iter().map(item_line));
            }
            Mark::Item(item, _) => parts.push(item_line(&item)),
            Mark::Block(Block::Image { alt }) => parts.push(format!("![{alt}]()")),
            Mark::Note(_) | Mark::PageBreak => {}
        }
    }
    parts.join(" ").replace('\n', " ")
}

fn item_line(item: &ListItem) -> String {
    format!("{} {}", item.label.as_deref().unwrap_or("•"), item.text)
}

pub(super) fn is_heading_like(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() <= 100
        && text.chars().any(char::is_alphabetic)
        && !text.ends_with(['.', ',', ';', ':', '!', '。', '，', '；', '：', '！'])
}
