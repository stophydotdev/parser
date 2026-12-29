use super::classify::{JUNK, NEGATIVE};
use super::content::{Stat, element_children};
use super::parse::Document;
use super::tag::Tag;

/// No heading control's text is longer than this.
const CONTROL_CHARS: u32 = 16;
/// No more of the `<title>` than this is compared with a heading, so checking every heading
/// stays linear.
const TITLE_CHARS: usize = 512;
/// A section with more of its text in links than this is a list of links, not prose.
pub(super) const PROSE_LINKED: f32 = 0.5;

/// The heading that titles `section`: an `h2` to `h6` that is its first element, alone or in
/// a wrapper that comes first, and that no class or id marks as page furniture. An `h1` heads
/// the page, not a section.
pub(super) fn title(document: &Document, section: u32) -> Option<u32> {
    let nodes = &document.nodes;
    let mut first = element_children(document, section).next()?;
    if nodes[first as usize].tag == Tag::Div && nodes[first as usize].flags & JUNK == 0 {
        first = element_children(document, first).next()?;
    }
    let heading = nodes[first as usize];
    (heading.tag.is_heading() && heading.tag != Tag::H1 && heading.flags & (JUNK | NEGATIVE) == 0)
        .then_some(first)
}

/// Whether `section` has a [`title`] and is not mostly links.
pub(super) fn is_titled(document: &Document, stats: &[Stat], section: u32) -> bool {
    stats[section as usize].link_density() <= PROSE_LINKED && title(document, section).is_some()
}

/// Whether `section` is titled prose: [`is_titled`] over paragraphs.
pub(super) fn is_titled_prose(document: &Document, stats: &[Stat], section: u32) -> bool {
    stats[section as usize].paragraphs > 0 && is_titled(document, stats, section)
}

/// The controls beside the heading that `wrapper` holds, such as Wikipedia's "[edit]", when
/// the wrapper holds nothing else: each is a short run of link text with at most a bracket on
/// either side.
pub(super) fn heading_controls(document: &Document, stats: &[Stat], wrapper: u32) -> Vec<u32> {
    let mut children = element_children(document, wrapper);
    let first = children.next();
    if !first.is_some_and(|first| document.nodes[first as usize].tag.is_heading()) {
        return Vec::new();
    }
    let mut controls = Vec::new();
    for child in children {
        let stat = stats[child as usize];
        let links = u32::from(stat.anchors);
        if matches!(
            document.nodes[child as usize].tag,
            Tag::Ul | Tag::Ol | Tag::Dl
        ) || stat.items > 0
            || links > 2
            || stat.links == 0
            || stat.chars > CONTROL_CHARS * links
            || stat.chars - stat.links > links + 1
        {
            return Vec::new();
        }
        controls.push(child);
    }
    let text: u32 = element_children(document, wrapper)
        .map(|child| stats[child as usize].chars)
        .sum();
    if text < stats[wrapper as usize].chars {
        return Vec::new();
    }
    controls
}

/// The permalinks inside `heading`, such as a trailing "¶" or "#": links to a fragment whose
/// text has no letter or digit.
pub(super) fn permalinks(document: &Document, heading: u32) -> Vec<u32> {
    let nodes = &document.nodes;
    let end = nodes[heading as usize].end;
    let mut found = Vec::new();
    let mut index = heading + 1;
    while index < end {
        let node = nodes[index as usize];
        if node.tag == Tag::A && document.str(node.value).contains('#') {
            let text = &nodes[index as usize + 1..node.end as usize];
            let symbolic = text.iter().all(|inner| {
                inner.tag != Tag::Text
                    || !document.str(inner.value).chars().any(char::is_alphanumeric)
            });
            if symbolic {
                found.push(index);
            }
            index = node.end;
        } else {
            index += 1;
        }
    }
    found
}

/// Readability's test for a heading that repeats the page title, which is metadata rather than
/// article text: most of the heading's words appear in the `<title>`.
pub(super) fn repeats_title(document: &Document, index: u32) -> bool {
    let (title, heading) = title_and_heading(document, index);
    let length = |words: &[String]| words.iter().map(|word| word.len() + 1).sum::<usize>();
    let unique: Vec<String> = heading
        .iter()
        .filter(|word| !title.contains(word))
        .cloned()
        .collect();
    !title.is_empty()
        && !heading.is_empty()
        && (length(&unique) as f32) < 0.25 * length(&heading) as f32
}

/// Whether a heading says exactly what the `<title>` does.
pub(super) fn is_page_title(document: &Document, index: u32) -> bool {
    let (title, heading) = title_and_heading(document, index);
    !title.is_empty() && title == heading
}

/// The words of the `<title>` and of a heading.
fn title_and_heading(document: &Document, index: u32) -> (Vec<String>, Vec<String>) {
    let title = document.str(document.title);
    let end = title.char_indices().nth(TITLE_CHARS);
    let title = words(&title[..end.map_or(title.len(), |(at, _)| at)]);
    let mut heading = String::new();
    for node in &document.nodes[index as usize + 1..document.nodes[index as usize].end as usize] {
        if node.tag == Tag::Text {
            heading.push_str(document.str(node.value));
            heading.push(' ');
        }
    }
    (title, words(&heading))
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::content::stats;
    use super::super::parse::parse;
    use super::*;

    fn find(document: &Document, tag: Tag) -> u32 {
        document
            .nodes
            .iter()
            .position(|node| node.tag == tag)
            .unwrap() as u32
    }

    #[test]
    fn finds_controls_only_beside_a_heading_in_its_own_wrapper() {
        let controls = |html: &str| {
            let document = parse(html, false).unwrap();
            let stats = stats(&document);
            heading_controls(&document, &stats, find(&document, Tag::Div)).len()
        };
        let edit = r#"<div><h2>History</h2><span>[<a href="/e">edit</a>]</span></div>"#;
        assert_eq!(controls(edit), 1);
        let dated = r#"<div><h2>History</h2><span>March 2024</span></div>"#;
        assert_eq!(controls(dated), 0);
        let loose = r#"<div><h2>History</h2>Since 1990 <a href="/e">edit</a></div>"#;
        assert_eq!(controls(loose), 0);
    }

    #[test]
    fn finds_symbol_permalinks_inside_a_heading() {
        let permalinks = |html: &str| {
            let document = parse(html, false).unwrap();
            permalinks(&document, find(&document, Tag::H2)).len()
        };
        assert_eq!(permalinks(r##"<h2>Tasks<a href="#tasks">¶</a></h2>"##), 1);
        assert_eq!(permalinks(r##"<h2><a href="/a#b">Tasks</a></h2>"##), 0);
        assert_eq!(permalinks(r#"<h2>Tasks<a href="/tasks">→</a></h2>"#), 0);
    }

    #[test]
    fn a_section_is_titled_by_a_leading_section_heading() {
        let titled = |html: &str| {
            let document = parse(html, false).unwrap();
            title(&document, find(&document, Tag::Section)).is_some()
        };
        assert!(titled(
            "<section><h3>Locking</h3><p>Rows lock.</p></section>"
        ));
        assert!(titled(
            r#"<section><div class="mw-heading"><h2>History</h2></div><p>x</p></section>"#
        ));
        assert!(!titled("<section><h1>Page</h1><p>x</p></section>"));
        assert!(!titled("<section><p>x</p><h2>Later</h2></section>"));
        assert!(!titled(
            r#"<section><h3 class="widget-title">More news</h3><p>x</p></section>"#
        ));
    }
}
