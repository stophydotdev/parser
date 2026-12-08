use std::collections::HashMap;

use super::pages::Mark;
use crate::model::Block;

/// Starts the destination of a link to a bookmark until the bookmark's heading is known. Word
/// documents are XML 1.0 text, which never holds this private-use character.
const ANCHOR: char = '\u{E000}';

/// The link destination standing for the bookmark `name`.
pub(super) fn internal(name: &str) -> String {
    format!("{ANCHOR}{name}")
}

/// Points links at the headings their bookmarks sit in, by the heading's GitHub anchor, and
/// turns links to any other bookmark back into plain text. `bookmarks` maps a bookmark name
/// to the index of its heading in `marks`.
pub(super) fn resolve_all(
    marks: &mut [Mark],
    endnotes: &mut [Block],
    bookmarks: &HashMap<String, usize>,
) {
    let mut slugs = HashMap::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (index, mark) in marks.iter().enumerate() {
        if let Mark::Block(Block::Heading { text, .. }) = mark {
            let base = slug(text);
            let count = seen.entry(base.clone()).or_default();
            let slug = match *count {
                0 => base,
                count => format!("{base}-{count}"),
            };
            *count += 1;
            slugs.insert(index, slug);
        }
    }
    let targets: HashMap<&str, &str> = bookmarks
        .iter()
        .filter_map(|(name, index)| Some((name.as_str(), slugs.get(index)?.as_str())))
        .collect();
    for mark in marks {
        match mark {
            Mark::Block(block) | Mark::Note(block) => resolve_block(block, &targets),
            Mark::Item(item) => resolve(&mut item.text, &targets),
            Mark::Candidate {
                heading, paragraph, ..
            } => {
                resolve(heading, &targets);
                resolve(paragraph, &targets);
            }
            Mark::PageBreak | Mark::SectionEnd(_) => {}
        }
    }
    for block in endnotes {
        resolve_block(block, &targets);
    }
}

fn resolve_block(block: &mut Block, targets: &HashMap<&str, &str>) {
    match block {
        Block::Heading { text, .. } | Block::Paragraph(text) => resolve(text, targets),
        Block::List(items) => {
            for item in items {
                resolve(&mut item.text, targets);
            }
        }
        Block::Table(rows) => {
            for cell in rows.iter_mut().flatten() {
                resolve(cell, targets);
            }
        }
        Block::Grid(rows) => {
            for cell in rows.iter_mut().flatten() {
                resolve(&mut cell.text, targets);
            }
        }
        Block::Quote(blocks) => {
            for block in blocks {
                resolve_block(block, targets);
            }
        }
        Block::Image { .. } | Block::Code { .. } => {}
    }
}

fn resolve(text: &mut String, targets: &HashMap<&str, &str>) {
    while let Some(start) = text.find(ANCHOR) {
        let end = text[start..]
            .find(')')
            .map_or(text.len(), |offset| start + offset);
        let name = &text[start + ANCHOR.len_utf8()..end];
        if let Some(slug) = targets.get(name) {
            let destination = format!("#{slug}");
            text.replace_range(start..end, &destination);
            continue;
        }
        let Some(close) = start
            .checked_sub(2)
            .filter(|close| &text[*close..start] == "](")
        else {
            text.remove(start);
            continue;
        };
        let after = (end + 1).min(text.len());
        let Some(open) = opener(&text[..close]) else {
            text.replace_range(close..after, "");
            continue;
        };
        let mut head = text[..open].to_owned();
        let mut middle = text[open + 1..close].to_owned();
        let mut tail = text[after..].to_owned();
        if let Some((left, right)) = rejoin(&head, &middle) {
            (head, middle) = (left, right);
        }
        if let Some((left, right)) = rejoin(&middle, &tail) {
            (middle, tail) = (left, right);
        }
        *text = head + &middle + &tail;
    }
}

/// Removing a link leaves emphasis that the link closed and reopened around itself, such as
/// `*see* *Table 1*`; this drops the delimiter runs that close at the end of `left` and reopen
/// at the start of `right`.
fn rejoin(left: &str, right: &str) -> Option<(String, String)> {
    const RUNS: [char; 3] = ['*', '_', '~'];
    let (left, left_space) = left
        .strip_suffix(' ')
        .map_or((left, ""), |left| (left, " "));
    let (right, right_space) = right
        .strip_prefix(' ')
        .map_or((right, ""), |right| (right, " "));
    let kept = left.trim_end_matches(RUNS);
    let closing = &left[kept.len()..];
    let opening = &right[..right.len() - right.trim_start_matches(RUNS).len()];
    if closing.is_empty() || kept.ends_with('\\') || !closing.chars().rev().eq(opening.chars()) {
        return None;
    }
    Some((
        format!("{kept}{left_space}{right_space}"),
        right[opening.len()..].to_owned(),
    ))
}

/// The `[` that opens the link text ending at the end of `text`. Link text escapes its own
/// brackets, so this is the last unescaped `[` that does not start a footnote reference.
fn opener(text: &str) -> Option<usize> {
    text.match_indices('[')
        .rev()
        .map(|(index, _)| index)
        .find(|&index| {
            let slashes = text[..index]
                .bytes()
                .rev()
                .take_while(|&byte| byte == b'\\')
                .count();
            slashes % 2 == 0 && !text[index + 1..].starts_with('^')
        })
}

/// The anchor GitHub gives a heading: lowercase letters, digits, `-` and `_`, with each space
/// as a hyphen.
fn slug(heading: &str) -> String {
    heading
        .chars()
        .filter_map(|ch| match ch {
            ' ' | '\n' => Some('-'),
            '-' | '_' => Some(ch),
            ch if ch.is_alphanumeric() => Some(ch),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_point_at_heading_anchors_or_become_text() {
        let link = |text: &str, name: &str| format!("[{text}]({})", internal(name));
        let mut marks = vec![
            Mark::Item(crate::model::ListItem {
                depth: 0,
                ordered: false,
                label: None,
                text: link("1.1 Purpose & Scope 3", "_Toc1"),
            }),
            Mark::Block(Block::Paragraph(format!(
                "See {} and {}.",
                link("**Table \\[2\\]**", "_Ref9"),
                link("Purpose", "_Toc2")
            ))),
            Mark::Block(Block::Heading {
                level: 2,
                text: "1.1 Purpose & Scope".to_owned(),
            }),
            Mark::Block(Block::Heading {
                level: 2,
                text: "1.1 Purpose & Scope".to_owned(),
            }),
        ];
        let bookmarks = HashMap::from([("_Toc1".to_owned(), 2), ("_Toc2".to_owned(), 3)]);
        resolve_all(&mut marks, &mut [], &bookmarks);
        let Mark::Item(item) = &marks[0] else {
            unreachable!()
        };
        assert_eq!(item.text, "[1.1 Purpose & Scope 3](#11-purpose--scope)");
        let Mark::Block(Block::Paragraph(text)) = &marks[1] else {
            unreachable!()
        };
        assert_eq!(
            text,
            "See **Table \\[2\\]** and [Purpose](#11-purpose--scope-1)."
        );

        let mut text = format!(
            "*If driving, complete* {} *below.*",
            link("*Table 1*", "_Ref1")
        );
        resolve(&mut text, &HashMap::new());
        assert_eq!(text, "*If driving, complete Table 1 below.*");
    }
}
