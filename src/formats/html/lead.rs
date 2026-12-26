use super::classify::{CAPTION, JUNK, META};
use super::content::{Stat, is_chrome_tag};
use super::forum::POST_CHROME;
use super::kind::Kind;
use super::parse::{DROPPED, Document, HIDDEN, ROLE_CHROME, ROLE_MAIN};
use super::product::PRODUCT_CHROME;
use super::section::{PROSE_LINKED, repeats_title};
use super::tag::Tag;

/// An introduction has at most this many paragraphs.
const PARAGRAPHS: usize = 3;

/// What to render before `area`: the page's title, when it comes before the area and outside
/// it, and the paragraphs between the two that introduce the area. A forum thread has no
/// introduction but its first post.
pub(super) fn before(document: &Document, stats: &[Stat], area: u32, kind: Kind) -> Vec<u32> {
    let Some(title) = title(document, stats, area) else {
        return Vec::new();
    };
    let nodes = &document.nodes;
    let mut lead = vec![title];
    if kind.forum {
        return lead;
    }
    let mut index = nodes[title as usize].end;
    while index < area && lead.len() <= PARAGRAPHS {
        let node = nodes[index as usize];
        if node.end > area {
            index += 1;
            continue;
        }
        let furniture = JUNK | META | CAPTION | POST_CHROME | PRODUCT_CHROME | ROLE_CHROME;
        if node.flags & (HIDDEN | DROPPED | furniture) != 0 || is_chrome_tag(node.tag) {
            index = node.end;
            continue;
        }
        if node.tag == Tag::P {
            let stat = stats[index as usize];
            if stat.chars > 0 && stat.link_density() <= PROSE_LINKED {
                lead.push(index);
            }
            index = node.end;
            continue;
        }
        index += 1;
    }
    lead
}

/// The page's first visible `<h1>` before `area` and outside it that is not furniture. One
/// outside the main element, or in the page's own header, must repeat the `<title>`, and a
/// site's name that links to its home page is no title.
fn title(document: &Document, stats: &[Stat], area: u32) -> Option<u32> {
    let nodes = &document.nodes;
    let mut index = 1;
    let mut main_end = 0;
    let mut header_end = 0;
    while index < area {
        let node = nodes[index as usize];
        if node.tag == Tag::Main || node.flags & ROLE_MAIN != 0 {
            main_end = main_end.max(node.end);
        } else if node.tag == Tag::Header && index >= main_end {
            header_end = header_end.max(node.end);
        }
        let landmark = node.flags & ROLE_CHROME != 0 && node.tag != Tag::Header;
        if node.flags & (HIDDEN | DROPPED | POST_CHROME | PRODUCT_CHROME) != 0
            || landmark
            || matches!(node.tag, Tag::Nav | Tag::Aside | Tag::Footer)
        {
            index = node.end;
            continue;
        }
        if node.tag == Tag::H1 && stats[index as usize].chars > 0 {
            if node.end > area {
                return None;
            }
            let certain = index < main_end || index >= header_end;
            if !links_home(document, index) && (certain || repeats_title(document, index)) {
                return Some(index);
            }
            index = node.end;
            continue;
        }
        index += 1;
    }
    None
}

/// Whether a heading holds, or sits in, a link to the site's home page.
fn links_home(document: &Document, heading: u32) -> bool {
    let nodes = &document.nodes;
    let inside = &nodes[heading as usize + 1..nodes[heading as usize].end as usize];
    let parent = nodes[nodes[heading as usize].parent as usize];
    inside
        .iter()
        .chain([&parent])
        .filter(|node| node.tag == Tag::A && !node.value.is_empty())
        .any(|node| {
            let href = document.str(node.value).trim();
            let path = href.split_once("://").map_or(href, |(_, rest)| {
                rest.find('/').map_or("/", |slash| &rest[slash..])
            });
            matches!(
                path,
                "/" | "./" | "index.html" | "/index.html" | "/index.php"
            )
        })
}
