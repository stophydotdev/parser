use std::collections::{BTreeMap, HashMap};

use crate::model::{Block, ListItem};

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
pub(super) fn paginate(
    marks: Vec<Mark>,
    sections: &[bool],
    endnotes: Vec<Block>,
    title: bool,
) -> Vec<Vec<Block>> {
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
            Mark::Item(item) => page.items.push(item),
            Mark::Note(note) => page.notes.push(note),
            Mark::PageBreak => pages.push(page.finish()),
            Mark::Candidate { paragraph, .. } => {
                page.flush_list();
                page.blocks.push(Block::Paragraph(paragraph));
            }
            Mark::SectionEnd(index) => {
                if sections.get(index + 1) == Some(&true) {
                    pages.push(page.finish());
                }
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
    items: Vec<ListItem>,
    notes: Vec<Block>,
}

impl Page {
    fn flush_list(&mut self) {
        if !self.items.is_empty() {
            self.blocks
                .push(Block::List(std::mem::take(&mut self.items)));
        }
    }

    fn finish(&mut self) -> Vec<Block> {
        self.flush_list();
        let mut blocks = std::mem::take(&mut self.blocks);
        blocks.append(&mut self.notes);
        blocks
    }
}
