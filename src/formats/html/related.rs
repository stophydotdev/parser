use super::content::{Stat, element_children, remove};
use super::parse::Document;
use super::tag::Tag;

/// A block of other stories holds at most this share of the article's text.
const MOST: f32 = 0.34;
/// No heading of such a block is longer than this.
const HEADING_CHARS: u32 = 40;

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
        let block: Vec<u32> = element_children(document, parent)
            .skip_while(|&child| child < head)
            .take_while(|&child| child == head || !outranks(nodes[child as usize].tag, node.tag))
            .filter(|&child| !removed[child as usize])
            .collect();
        let chars: u32 = block.iter().map(|&child| stats[child as usize].chars).sum();
        let end = block
            .last()
            .map_or(node.end, |&last| nodes[last as usize].end);
        if chars as f32 <= MOST * stats[root as usize].chars as f32 {
            for child in block {
                remove(document, stats, removed, child);
            }
            index = end;
        } else {
            index = node.end;
        }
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
    let inside = heading as usize + 1..document.nodes[heading as usize].end as usize;
    let words: Vec<String> = document.nodes[inside]
        .iter()
        .filter(|node| node.tag == Tag::Text)
        .flat_map(|node| document.str(node.value).split_whitespace())
        .map(str::to_lowercase)
        .collect();
    let text = words.join(" ");
    HEADINGS.contains(&text.trim_end_matches([':', '…', '.']))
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
