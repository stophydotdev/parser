use super::classify::CHROME;
use super::content::{Stat, remove};
use super::forum::POST_CHROME;
use super::parse::{DROPPED, Document, HIDDEN, ROLE_CHROME, SPACE};
use super::product::PRODUCT_CHROME;
use super::tag::Tag;

/// A link list holds at least this many links.
const LIST_LINKS: u16 = 5;
/// A link list has at least this share of its text in links.
const LIST_LINKED: f32 = 0.8;
/// Link lists are kept when they would take more than this share of the area's text.
const MOST_PRUNED: f32 = 0.5;
/// No post control's text is longer than this.
const CONTROL_CHARS: u32 = 16;
/// No post control's link holds more nodes than this, so checking every link stays linear.
const CONTROL_NODES: u32 = 32;
/// Link texts that are a post's controls rather than its content.
const CONTROLS: &[&str] = &[
    "reply",
    "reply to this",
    "reply with quote",
    "quote",
    "permalink",
    "flag",
    "report",
    "share",
];

fn is_excluded(flags: u32) -> bool {
    flags & (HIDDEN | DROPPED) != 0
}

/// The page's text, leaving out the navigation, headers, footers and sidebars around `area`.
pub(super) fn page_text(document: &Document, stats: &[Stat], area: u32) -> u32 {
    let nodes = &document.nodes;
    let mut text = stats[0].chars;
    let mut index = 1;
    while index < nodes.len() as u32 {
        let node = nodes[index as usize];
        let holds_area = index <= area && area < node.end;
        if index == area || is_excluded(node.flags) {
            index = node.end;
            continue;
        }
        if !holds_area
            && (matches!(node.tag, Tag::Nav | Tag::Aside | Tag::Header | Tag::Footer)
                || node.flags & (ROLE_CHROME | CHROME) != 0)
        {
            text = text.saturating_sub(stats[index as usize].chars);
            index = node.end;
            continue;
        }
        index += 1;
    }
    text
}

/// What to render for `area`: the page's first visible `<h1>` outside navigation, headers,
/// footers, sidebars and forum or product furniture, when it comes before the area and
/// outside it, then the area.
pub(super) fn with_title(document: &Document, stats: &[Stat], area: u32) -> Vec<u32> {
    let nodes = &document.nodes;
    let mut index = 1;
    while index < area {
        let node = nodes[index as usize];
        if is_excluded(node.flags)
            || matches!(node.tag, Tag::Nav | Tag::Aside | Tag::Header | Tag::Footer)
            || node.flags & (ROLE_CHROME | POST_CHROME | PRODUCT_CHROME) != 0
        {
            index = node.end;
            continue;
        }
        if node.tag == Tag::H1 && stats[index as usize].chars > 0 {
            return if node.end <= area {
                vec![index, area]
            } else {
                vec![area]
            };
        }
        index += 1;
    }
    vec![area]
}

/// Removes link lists and post controls, such as a lone "Reply" link, the way Stophy's
/// cleaner does, from the areas that skip Readability's conditional cleaning.
pub(super) fn tidy(document: &Document, stats: &mut [Stat], removed: &mut [bool], root: u32) {
    let lists = outermost(document, removed, root, |index| {
        is_link_list(document, stats, removed, index)
    });
    let pruned: u32 = lists.iter().map(|&list| stats[list as usize].chars).sum();
    if pruned as f32 <= MOST_PRUNED * stats[root as usize].chars as f32 {
        for list in lists {
            remove(document, stats, removed, list);
        }
    }
    let controls = below(document, removed, root, |index| {
        let chars = stats[index as usize].chars;
        if is_control(document, index, chars) {
            chars
        } else {
            0
        }
    });
    for control in outermost(document, removed, root, |index| {
        let chars = stats[index as usize].chars;
        chars > 0 && controls[(index - root) as usize] == chars
    }) {
        remove(document, stats, removed, control);
    }
}

/// Sums `own` over each subtree inside `root`, leaving out removed and hidden ones, in one pass
/// from the last node to the first. Index `i` holds the sum for node `root + i`.
fn below(document: &Document, removed: &[bool], root: u32, own: impl Fn(u32) -> u32) -> Vec<u32> {
    let nodes = &document.nodes;
    let end = nodes[root as usize].end;
    let mut sums = vec![0; (end - root) as usize];
    for index in (root + 1..end).rev() {
        let node = nodes[index as usize];
        if removed[index as usize] || is_excluded(node.flags) {
            continue;
        }
        let at = (index - root) as usize;
        sums[at] += own(index);
        sums[(node.parent - root) as usize] += sums[at];
    }
    sums
}

/// The outermost elements inside `root` that `wanted` accepts, skipping removed subtrees.
fn outermost(
    document: &Document,
    removed: &[bool],
    root: u32,
    mut wanted: impl FnMut(u32) -> bool,
) -> Vec<u32> {
    let nodes = &document.nodes;
    let mut found = Vec::new();
    let mut index = root + 1;
    while index < nodes[root as usize].end {
        let node = nodes[index as usize];
        if removed[index as usize] || is_excluded(node.flags) {
            index = node.end;
        } else if node.tag != Tag::Text && wanted(index) {
            found.push(index);
            index = node.end;
        } else {
            index += 1;
        }
    }
    found
}

/// Whether `index` is a short link whose whole text is a post control.
fn is_control(document: &Document, index: u32, chars: u32) -> bool {
    let node = document.nodes[index as usize];
    if node.tag != Tag::A || chars > CONTROL_CHARS || node.end - index > CONTROL_NODES {
        return false;
    }
    let mut words = String::new();
    for inner in &document.nodes[index as usize + 1..node.end as usize] {
        if inner.tag == Tag::Text {
            for word in document.str(inner.value).split_whitespace() {
                if !words.is_empty() {
                    words.push(' ');
                }
                words.push_str(word);
            }
        }
    }
    CONTROLS
        .iter()
        .any(|control| words.eq_ignore_ascii_case(control))
}

/// Stophy's test for a list of links: five or more, holding most of its text, with no heading,
/// paragraph of prose or text just before it to introduce it.
fn is_link_list(document: &Document, stats: &[Stat], removed: &[bool], index: u32) -> bool {
    let stat = stats[index as usize];
    matches!(
        document.nodes[index as usize].tag,
        Tag::Ul | Tag::Ol | Tag::Dl
    ) && stat.anchors >= LIST_LINKS
        && stat.chars > 0
        && stat.links as f32 >= LIST_LINKED * stat.chars as f32
        && !is_introduced(document, stats, removed, index)
}

/// Whether the nearest node before `index` under the same parent, past spaces, line breaks and
/// removed elements, is text, a heading or a paragraph of prose.
fn is_introduced(document: &Document, stats: &[Stat], removed: &[bool], index: u32) -> bool {
    let nodes = &document.nodes;
    let parent = nodes[index as usize].parent;
    let mut next = index;
    while next > parent + 1 {
        let mut sibling = next - 1;
        while nodes[sibling as usize].parent != parent {
            sibling = nodes[sibling as usize].parent;
        }
        next = sibling;
        let node = nodes[sibling as usize];
        let stat = stats[sibling as usize];
        if removed[sibling as usize] || node.tag == Tag::Br || node.flags & SPACE != 0 {
            continue;
        }
        return node.tag == Tag::Text
            || node.tag.is_heading()
            || (node.tag == Tag::P && stat.links * 2 < stat.chars);
    }
    false
}
