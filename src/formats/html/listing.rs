use super::classify::JUNK;
use super::content::{Stat, element_children};
use super::parse::{DROPPED, Document, HIDDEN, ROLE_CHROME};
use super::section::title;
use super::tag::Tag;

/// A listing has at least this many items.
const ITEMS: u32 = 4;
/// A listing's items average at least this many characters outside links, such as a price,
/// an author or a summary, so a menu of bare links is not one.
const ITEM_TEXT: u32 = 8;

/// The container of the page's listing, such as search results, a product grid or a page of
/// quotes: the run of sibling items styled alike, each with a link, that holds the most text
/// outside links. Navigation, headers, footers, sidebars and furniture hold no listing.
pub(super) fn find(document: &Document, stats: &[Stat]) -> Option<u32> {
    let nodes = &document.nodes;
    let mut best: Option<(u32, u32)> = None;
    let mut index = 1;
    while index < nodes.len() as u32 {
        let node = nodes[index as usize];
        if node.tag == Tag::Text {
            index += 1;
            continue;
        }
        if is_furniture(node.tag, node.flags) {
            index = node.end;
            continue;
        }
        if let Some(text) = longest_run(document, stats, index)
            && best.is_none_or(|(most, _)| text > most)
        {
            best = Some((text, index));
        }
        index += 1;
    }
    best.map(|(_, container)| container)
}

fn is_furniture(tag: Tag, flags: u32) -> bool {
    flags & (HIDDEN | DROPPED | ROLE_CHROME | JUNK) != 0
        || matches!(
            tag,
            Tag::Nav | Tag::Aside | Tag::Header | Tag::Footer | Tag::Menu | Tag::Form
        )
}

/// The text outside links of the longest run of items under `parent` that makes a listing.
fn longest_run(document: &Document, stats: &[Stat], parent: u32) -> Option<u32> {
    let nodes = &document.nodes;
    let mut best = None;
    let mut run: Option<(u32, u32, u32)> = None;
    let mut finish = |run: Option<(u32, u32, u32)>| {
        if let Some((_, items, text)) = run
            && items >= ITEMS
            && text >= ITEM_TEXT * items
            && best.is_none_or(|most| text > most)
        {
            best = Some(text);
        }
    };
    for child in element_children(document, parent) {
        let node = nodes[child as usize];
        let stat = stats[child as usize];
        let item = matches!(node.tag, Tag::Li | Tag::Div | Tag::Article | Tag::Section)
            && !is_furniture(node.tag, node.flags)
            && stat.anchors > 0
            && !is_section(document, stats, child);
        let text = stat.chars - stat.links;
        run = match run {
            Some((first, items, sum)) if item && nodes[first as usize].same_style(&node) => {
                Some((first, items + 1, sum + text))
            }
            _ => {
                finish(run);
                item.then_some((child, 1, text))
            }
        };
    }
    finish(run);
    best
}

/// Whether `item` is a section of an article rather than an item of a listing: it opens with
/// a heading whose text is not a link, where a listing's item links its title to the item.
fn is_section(document: &Document, stats: &[Stat], item: u32) -> bool {
    title(document, item).is_some_and(|heading| {
        let stat = stats[heading as usize];
        stat.links * 2 < stat.chars
    })
}

#[cfg(test)]
mod tests {
    use super::super::content::stats;
    use super::super::parse::parse;
    use super::*;

    fn listing(html: &str) -> Option<String> {
        let document = parse(html, false).unwrap();
        let container = find(&document, &stats(&document))?;
        let node = document.nodes[container as usize];
        Some(format!("{:?}", node.tag))
    }

    fn items(class: &str, count: usize) -> String {
        (0..count)
            .map(|at| {
                format!(
                    r#"<li class="{class}"><a href="/b/{at}">Book {at}</a> £12.{at}0 In stock</li>"#
                )
            })
            .collect()
    }

    #[test]
    fn finds_the_run_of_items_styled_alike() {
        let grid = format!("<body><ol>{}</ol></body>", items("card", 6));
        assert_eq!(listing(&grid).as_deref(), Some("Ol"));
        let plain = format!("<body><ul>{}</ul></body>", items("", 5));
        assert_eq!(listing(&plain).as_deref(), Some("Ul"));
        let mixed = format!("<body><ol>{}{}</ol></body>", items("a", 2), items("b", 2));
        assert_eq!(listing(&mixed), None);
        let teasers: String = (0..5)
            .map(|at| format!(r#"<div><h3><a href="/s/{at}">Story {at}</a></h3><p>Summary of story {at}.</p></div>"#))
            .collect();
        assert_eq!(
            listing(&format!("<main>{teasers}</main>")).as_deref(),
            Some("Main")
        );
    }

    #[test]
    fn an_article_in_sections_is_not_a_listing() {
        let sections: String = (0..5)
            .map(|at| {
                format!(r#"<section><h2>Part {at}</h2><p>Text of part {at}, see <a href="/r/{at}">this source</a>.</p></section>"#)
            })
            .collect();
        assert_eq!(listing(&format!("<main>{sections}</main>")), None);
    }

    #[test]
    fn menus_and_furniture_are_not_listings() {
        let menu: String = (0..8)
            .map(|at| format!(r#"<li><a href="/c/{at}">Category {at}</a></li>"#))
            .collect();
        assert_eq!(listing(&format!("<body><ul>{menu}</ul></body>")), None);
        let aside = format!("<body><aside><ol>{}</ol></aside></body>", items("card", 6));
        assert_eq!(listing(&aside), None);
    }
}
