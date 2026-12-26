use super::content::{Stat, remove};
use super::parse::Document;
use super::tag::Tag;

/// A block of other stories holds at most this share of the article's text.
const MOST: f32 = 0.34;
/// No heading of such a block is longer than this.
const HEADING_CHARS: u32 = 40;
/// No such block has more nodes beside its heading than this, so checking every heading stays
/// linear.
const BESIDE: usize = 256;

/// Headings, in lowercase, of blocks that lead a reader to other stories.
const HEADINGS: &[&str] = &[
    "you may also like",
    "you might also like",
    "you may also be interested in",
    "you might also be interested in",
    "recommended for you",
    "related articles",
    "related posts",
    "related stories",
    "related news",
    "more stories",
    "most popular",
    "most read",
    "read next",
];

/// Removes an article's blocks of other stories, which only their heading names: the heading
/// and what follows it in its parent, up to a heading of the same or a higher level.
pub(super) fn remove_blocks(
    document: &Document,
    stats: &mut [Stat],
    removed: &mut [bool],
    root: u32,
) {
    let nodes = &document.nodes;
    let mut index = root + 1;
    while index < nodes[root as usize].end {
        let node = nodes[index as usize];
        if removed[index as usize] {
            index = node.end;
            continue;
        }
        if !node.tag.is_heading() || !is_named(document, stats, index) {
            index += 1;
            continue;
        }
        let mut head = index;
        while nodes[head as usize].parent != root
            && stats[nodes[head as usize].parent as usize].chars == stats[index as usize].chars
        {
            head = nodes[head as usize].parent;
        }
        let parent = nodes[head as usize].parent;
        let siblings = nodes[parent as usize].end;
        let is_kept = |removed: &[bool], child: u32| {
            !removed[child as usize] && nodes[child as usize].tag != Tag::Text
        };
        let mut end = nodes[head as usize].end;
        let mut chars = stats[head as usize].chars;
        let mut beside = 0;
        while end < siblings && beside <= BESIDE && !outranks(nodes[end as usize].tag, node.tag) {
            beside += 1;
            if is_kept(removed, end) {
                chars += stats[end as usize].chars;
            }
            end = nodes[end as usize].end;
        }
        if beside > BESIDE || chars as f32 > MOST * stats[root as usize].chars as f32 {
            index = node.end;
            continue;
        }
        let mut child = head;
        while child < end {
            if is_kept(removed, child) {
                remove(document, stats, removed, child);
            }
            child = nodes[child as usize].end;
        }
        index = end;
    }
}

/// Whether `tag` is a heading of the same level as `heading` or a higher one.
fn outranks(tag: Tag, heading: Tag) -> bool {
    tag.is_heading() && (tag as u8) <= heading as u8
}

fn is_named(document: &Document, stats: &[Stat], heading: u32) -> bool {
    if stats[heading as usize].chars > HEADING_CHARS {
        return false;
    }
    let mut text = String::new();
    let inside = heading as usize + 1..document.nodes[heading as usize].end as usize;
    for node in document.nodes[inside]
        .iter()
        .filter(|node| node.tag == Tag::Text)
    {
        for word in document.str(node.value).split_whitespace() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(word);
        }
    }
    let text = text.trim_end_matches([':', '…', '.']);
    HEADINGS
        .iter()
        .any(|named| text.eq_ignore_ascii_case(named))
}

#[cfg(test)]
mod tests {
    use super::super::content::stats;
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn a_block_of_other_stories_ends_at_the_next_heading() {
        let prose = "The council met on Friday to decide on the plan. ".repeat(6);
        let html = format!(
            "<article><p>{prose}</p><div><h3>Related  stories:</h3></div><p>Snow</p><h4>Ice</h4>\
             <h3>Method</h3><p>We asked.</p><h2>Related work</h2></article>"
        );
        let document = parse(&html, false).unwrap();
        let mut stats = stats(&document);
        let mut removed = vec![false; document.nodes.len()];
        remove_blocks(&document, &mut stats, &mut removed, 0);
        let count = removed.iter().filter(|&&removed| removed).count();
        assert_eq!(count, 3);
    }
}
