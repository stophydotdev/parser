use super::numbering::Scheme;
use super::slide::{Bullet, Level, Paragraph, Run, Style};
use crate::formats::ooxml::Relationships;
use crate::model::{Block, ListItem};
use crate::render::{Emphasis, Inline};

/// Whether a hyperlink goes to a web page or a mail address.
fn web(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
    })
}

/// Bullet characters typed into the text instead of set as bullets. Symbol
/// and Wingdings bullets fall in the private use range U+F000 to U+F0FF.
const GLYPHS: [char; 13] = [
    '•', '◦', '▪', '●', '■', '‣', '⁃', '►', '➢', '➤', '✓', '✔', '❖',
];

/// What a paragraph sets for itself, without inheritance.
pub(super) fn own(paragraph: &Paragraph) -> Level {
    Level {
        bullet: paragraph.bullet,
        ..Level::default()
    }
}

/// Paragraphs as Markdown blocks, with `resolve` giving each paragraph's
/// bullet and emphasis from its list styles.
pub(super) fn text_blocks(
    paragraphs: &[Paragraph],
    resolve: impl Fn(&Paragraph) -> Level,
    links: &Relationships,
    blocks: &mut Vec<Block>,
) {
    let mut items = Vec::new();
    let mut numbers: [Option<(Scheme, u32)>; 9] = [None; 9];
    for paragraph in paragraphs {
        let glyph = paragraph
            .chars()
            .find(|character| !character.is_whitespace())
            .is_some_and(|first| {
                GLYPHS.contains(&first) || ('\u{f000}'..='\u{f0ff}').contains(&first)
            });
        let resolved = resolve(paragraph);
        let emphasis = |style: &Style| Emphasis {
            bold: style.bold.or(resolved.bold).unwrap_or(false),
            italic: style.italic.or(resolved.italic).unwrap_or(false),
            strike: style.strike,
        };
        let text = inline(&paragraph.runs, links, emphasis, glyph);
        if text.is_empty() {
            continue;
        }
        let level = usize::from(paragraph.level);
        numbers[level + 1..].fill(None);
        let kind = resolved.bullet.unwrap_or(Bullet::None);
        let label = if let Bullet::Ordered { scheme, start } = kind {
            let number = match numbers[level] {
                Some((previous, number)) if previous == scheme => number + 1,
                _ => start,
            };
            numbers[level] = Some((scheme, number));
            Some(scheme.label(number))
        } else {
            numbers[level] = None;
            None
        };
        if kind == Bullet::None && !glyph {
            if !items.is_empty() {
                blocks.push(Block::List(std::mem::take(&mut items)));
            }
            blocks.push(Block::Paragraph(text));
        } else {
            items.push(ListItem {
                depth: paragraph.level,
                ordered: label.is_some(),
                label,
                text,
            });
        }
    }
    if !items.is_empty() {
        blocks.push(Block::List(items));
    }
}

/// Runs as inline Markdown, with hyperlinks resolved through `links` and
/// each run's emphasis from `emphasis`. A run of only punctuation keeps the
/// emphasis before it, so a lone bold colon adds no markers. `glyph` drops
/// the first visible character, a bullet typed as text.
pub(super) fn inline(
    runs: &[Run],
    links: &Relationships,
    emphasis: impl Fn(&Style) -> Emphasis,
    mut glyph: bool,
) -> String {
    let mut inline = Inline::default();
    let mut link = None;
    let mut last = None;
    for run in runs {
        let mut text = run.text.as_str();
        if glyph {
            let Some((start, first)) = text.char_indices().find(|(_, c)| !c.is_whitespace()) else {
                continue;
            };
            text = &text[start + first.len_utf8()..];
            glyph = false;
        }
        let target = run
            .style
            .link
            .as_deref()
            .and_then(|id| links.external(id))
            .map(str::trim)
            .filter(|url| web(url));
        if target != link && !text.trim().is_empty() {
            if link.is_some() {
                inline.end_link();
            }
            if let Some(target) = target {
                inline.start_link(target);
            }
            link = target;
        }
        let marks = match last {
            Some(last) if !text.chars().any(char::is_alphanumeric) => last,
            _ => emphasis(&run.style),
        };
        if !text.trim().is_empty() {
            last = Some(marks);
        }
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                inline.line_break();
            }
            inline.text(line, marks);
        }
    }
    inline.finish()
}

/// Title paragraphs as one heading, without the emphasis that covers all of it.
pub(super) fn heading(paragraphs: &[Paragraph], links: &Relationships) -> String {
    let visible = || {
        paragraphs
            .iter()
            .flat_map(|paragraph| &paragraph.runs)
            .filter(|run| !run.text.trim().is_empty())
    };
    let bold = !visible().all(|run| run.style.bold == Some(true));
    let italic = !visible().all(|run| run.style.italic == Some(true));
    let strike = !visible().all(|run| run.style.strike);
    let emphasis = |style: &Style| Emphasis {
        bold: bold && style.bold == Some(true),
        italic: italic && style.italic == Some(true),
        strike: strike && style.strike,
    };
    paragraphs
        .iter()
        .map(|paragraph| inline(&paragraph.runs, links, emphasis, false))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A table cell's paragraphs on one line, with list items marked so they stay apart.
pub(super) fn cell_text(paragraphs: &[Paragraph], links: &Relationships) -> String {
    let mut blocks = Vec::new();
    text_blocks(paragraphs, own, links, &mut blocks);
    let mut parts = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(text) => parts.push(text),
            Block::List(items) => parts.extend(
                items
                    .into_iter()
                    .map(|item| format!("{} {}", item.label.as_deref().unwrap_or("•"), item.text)),
            ),
            _ => {}
        }
    }
    parts.join(" ")
}

/// Text as Markdown that shows it literally.
pub(super) fn escape(text: &str) -> String {
    let mut inline = Inline::default();
    inline.text(text, Emphasis::default());
    inline.finish()
}
