use std::collections::{BTreeMap, HashMap};

use super::fields::is_page_label;
use super::styles::Section;
use crate::formats::ooxml::item_line;
use crate::model::{Block, ListItem};
use crate::{ParseError, render};

/// Content in reading order, before it is grouped into pages.
#[derive(Debug)]
pub(super) enum Mark {
    Block(Block),
    Item(ListItem),
    Note(Block),
    PageBreak,
    /// The end of the section at this index of the document's sections.
    SectionEnd(usize),
    /// A short body paragraph that becomes a heading if its font is larger than body text.
    Candidate {
        size: u16,
        heading: String,
        paragraph: String,
    },
}

/// Turns candidates set in a font larger than body text into headings. Their level is the
/// shallowest styled heading level whose font is no larger, or their size rank when the
/// document has no styled headings. Before the first styled heading, only candidates as large
/// as the top styled level count, since smaller ones there are usually cover text.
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
    let top = heading_sizes.range(1..).next().map(|(_, size)| *size);
    let deepest = heading_sizes.keys().max().copied();
    let mut in_body = false;
    for mark in marks.iter_mut() {
        if let Mark::Block(Block::Heading { level, .. }) = mark {
            in_body |= *level > 0;
        }
        let Mark::Candidate {
            size,
            heading,
            paragraph,
        } = mark
        else {
            continue;
        };
        let level = match (top, deepest) {
            _ if !large(*size) => None,
            (Some(top), _) if !in_body && *size < top => None,
            (_, Some(deepest)) => Some(
                heading_sizes
                    .iter()
                    .filter(|(_, styled)| **styled <= *size)
                    .map(|(level, _)| *level)
                    .min()
                    .unwrap_or(deepest + 1),
            ),
            _ => ranked
                .iter()
                .position(|ranked| ranked == size)
                .map(|rank| u8::try_from(rank + 1).unwrap_or(6)),
        };
        let block = match level {
            Some(level) => Block::Heading {
                level: level.min(6),
                text: std::mem::take(heading),
            },
            None => Block::Paragraph(std::mem::take(paragraph)),
        };
        *mark = Mark::Block(block);
    }
}

pub(super) struct Pagination {
    pub pages: Vec<Vec<Block>>,
    /// Pairs of section and page indices, for sections that start a page.
    pub starts: Vec<(usize, usize)>,
}

/// Groups marks into pages: lists gather their items and footnotes close their page. Line
/// breaks inside paragraphs and list items become Markdown hard breaks.
pub(super) fn paginate(
    marks: Vec<Mark>,
    sections: &[Section],
    endnotes: Vec<Block>,
    title: bool,
) -> Pagination {
    let mut pages = Vec::new();
    let mut starts = Vec::new();
    if !sections.is_empty() {
        starts.push((0, 0));
    }
    let mut page = Page::default();
    for mark in marks {
        match mark {
            Mark::Block(mut block) => {
                if let Block::Heading { level, .. } = &mut block
                    && title
                {
                    *level = (*level + 1).min(6);
                }
                if let Block::Paragraph(text) = &mut block {
                    hard_breaks(text);
                }
                page.flush_list();
                page.blocks.push(block);
            }
            Mark::Item(mut item) => {
                hard_breaks(&mut item.text);
                page.items.push(item);
            }
            Mark::Note(note) => page.notes.push(note),
            Mark::PageBreak => pages.push(page.finish()),
            Mark::Candidate { mut paragraph, .. } => {
                hard_breaks(&mut paragraph);
                page.flush_list();
                page.blocks.push(Block::Paragraph(paragraph));
            }
            Mark::SectionEnd(index) => {
                if sections
                    .get(index + 1)
                    .is_some_and(|section| section.new_page)
                {
                    pages.push(page.finish());
                    starts.push((index + 1, pages.len()));
                }
            }
        }
    }
    let mut last = page.finish();
    last.extend(endnotes);
    pages.push(last);
    Pagination { pages, starts }
}

#[derive(Default)]
struct Page {
    blocks: Vec<Block>,
    items: Vec<ListItem>,
    notes: Vec<Block>,
}

impl Page {
    fn flush_list(&mut self) {
        if !self.items.is_empty() {
            let mut items = std::mem::take(&mut self.items);
            nest(&mut items);
            self.blocks.push(Block::List(items));
        }
    }

    fn finish(&mut self) -> Vec<Block> {
        self.flush_list();
        let mut blocks = std::mem::take(&mut self.blocks);
        blocks.append(&mut self.notes);
        blocks
    }
}

fn hard_breaks(text: &mut String) {
    if text.contains('\n') {
        *text = text.replace('\n', "\\\n");
    }
}

/// Turns Word list levels into nesting depths: a list can start at any level, and items
/// share a depth with the nearest earlier item at their level.
fn nest(items: &mut [ListItem]) {
    let mut levels: Vec<u8> = Vec::new();
    for item in items {
        while levels.last().is_some_and(|&level| level > item.depth) {
            levels.pop();
        }
        if levels.last() != Some(&item.depth) {
            levels.push(item.depth);
        }
        item.depth = u8::try_from(levels.len() - 1).unwrap_or(u8::MAX);
    }
}

/// Renders a note's content as the body of a Markdown footnote, which indents the blocks
/// after its first.
pub(super) fn note(marks: Vec<Mark>) -> Result<String, ParseError> {
    let blocks: Vec<Block> = paginate(marks, &[], Vec::new(), false)
        .pages
        .into_iter()
        .flatten()
        .map(|block| match block {
            Block::Heading { text, .. } => Block::Paragraph(text),
            block => block,
        })
        .collect();
    let mut markdown = String::new();
    for (index, line) in render::markdown(&blocks)?.lines().enumerate() {
        if index > 0 {
            markdown.push('\n');
            if !line.is_empty() {
                markdown.push_str("    ");
            }
        }
        markdown.push_str(line);
    }
    Ok(markdown)
}

/// Flattens the header or footer into paragraphs and removes page number labels.
pub(super) fn running_blocks(marks: Vec<Mark>) -> Vec<Block> {
    let mut texts = Vec::new();
    for block in paginate(marks, &[], Vec::new(), false)
        .pages
        .into_iter()
        .flatten()
    {
        match block {
            Block::Heading { text, .. } | Block::Paragraph(text) => texts.push(text),
            Block::Table(rows) => texts.extend(rows.into_iter().flatten()),
            block => texts.push(flatten(vec![Mark::Block(block)])),
        }
    }
    texts
        .into_iter()
        .map(|text| text.replace("Page of ", "").replace("PAGE OF ", ""))
        .filter(|text| !is_page_label(text))
        .map(Block::Paragraph)
        .collect()
}

/// Joins nested content into one line of inline Markdown.
pub(super) fn flatten(marks: Vec<Mark>) -> String {
    let mut parts = Vec::new();
    for mark in marks {
        match mark {
            Mark::Block(Block::Paragraph(text) | Block::Heading { text, .. }) => parts.push(text),
            Mark::Block(Block::Table(rows)) => parts.extend(rows.into_iter().map(|row| {
                row.into_iter()
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })),

            Mark::Block(Block::List(items)) => {
                parts.extend(items.iter().map(item_line));
            }
            Mark::Item(item) => parts.push(item_line(&item)),
            Mark::Candidate { paragraph, .. } => parts.push(paragraph),
            _ => {}
        }
    }
    parts.join(" ").replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_starting_below_the_top_level_keep_peers_together() {
        let item = |depth, text: &str| ListItem {
            depth,
            ordered: true,
            label: None,
            text: text.to_owned(),
        };
        let mut items = vec![
            item(2, "A"),
            item(2, "B"),
            item(3, "B.1"),
            item(3, "B.2"),
            item(2, "C"),
            item(1, "Up"),
        ];
        nest(&mut items);
        let depths: Vec<u8> = items.iter().map(|item| item.depth).collect();
        assert_eq!(depths, [0, 0, 1, 1, 0, 0]);
    }
}
