use super::compose::category;
use super::paragraph::{Bullet, Level, Paragraph, join};
use super::slide::{Content, Rect, Shape};

/// For a slide without a title placeholder, the text shape that holds its
/// title and how many of its leading paragraphs the title spans: a shape
/// named as a title, or else the opening paragraphs, not list items and not
/// plain after a bold one, of the one text box or body placeholder with text
/// in the slide's largest font, when that shape starts near the top, is the
/// slide's only text, or that font is half again as large as any other.
/// `rects` and `level` give each shape's position and each paragraph's
/// inherited style.
pub(super) fn fallback_title(
    shapes: &[Shape],
    rects: &[Option<Rect>],
    size: Rect,
    level: impl Fn(usize, &Paragraph) -> Level,
) -> Option<(usize, usize)> {
    let short = |paragraphs: &[Paragraph]| {
        let text = join(paragraphs);
        let lines = paragraphs
            .iter()
            .filter(|paragraph| !blank(paragraph))
            .count();
        lines <= 3 && text.chars().count() <= 150 && text.chars().any(char::is_alphabetic)
    };
    if let Some(title) = shapes.iter().enumerate().find_map(|(index, shape)| {
        let paragraphs = free_text(shape)?;
        (shape.name.to_lowercase().starts_with("tit") && short(paragraphs))
            .then_some((index, paragraphs.len()))
    }) {
        return Some(title);
    }
    let texts: Vec<(usize, &[Paragraph])> = shapes
        .iter()
        .enumerate()
        .filter_map(|(index, shape)| match &shape.content {
            Content::Text(paragraphs) if !paragraphs.iter().all(blank) => {
                Some((index, paragraphs.as_slice()))
            }
            _ => None,
        })
        .collect();
    let sizes = || {
        texts.iter().flat_map(|(index, paragraphs)| {
            paragraphs
                .iter()
                .filter(|paragraph| !blank(paragraph))
                .filter_map(|paragraph| paragraph.size.or(level(*index, paragraph).size))
        })
    };
    let largest = sizes().max().filter(|largest| *largest >= 2000)?;
    let dominant = sizes()
        .filter(|size| *size < largest)
        .all(|size| size * 3 <= largest * 2);
    let in_largest = |index: usize, paragraph: &Paragraph| {
        let level = level(index, paragraph);
        !blank(paragraph)
            && paragraph.size.or(level.size) == Some(largest)
            && matches!(level.bullet, None | Some(Bullet::None))
    };
    let mut holders = texts.iter().filter(|(index, paragraphs)| {
        paragraphs
            .iter()
            .any(|paragraph| in_largest(*index, paragraph))
    });
    let &(index, paragraphs) = holders.next()?;
    if holders.next().is_some()
        || shapes[index]
            .placeholder
            .as_ref()
            .is_some_and(|placeholder| category(&placeholder.kind) != "body")
    {
        return None;
    }
    let start = paragraphs.iter().position(|paragraph| !blank(paragraph))?;
    let in_title = |paragraph: &Paragraph| {
        in_largest(index, paragraph) && (bold(paragraph) || !bold(&paragraphs[start]))
    };
    let end = start
        + paragraphs[start..]
            .iter()
            .take_while(|paragraph| in_title(paragraph) || blank(paragraph))
            .count();
    let top = rects[index].is_some_and(|rect| rect.y < size.height * 0.3);
    (start < end
        && !paragraphs[end..].iter().any(in_title)
        && short(&paragraphs[..end])
        && (top || dominant || texts.len() == 1))
        .then_some((index, end))
}

/// How many leading paragraphs of a title placeholder form the heading: all
/// of them, unless a bold first line is followed by a plain one, such as a
/// name to fill in under a bold title.
pub(super) fn title_span(paragraphs: &[Paragraph]) -> usize {
    match paragraphs.iter().find(|paragraph| !blank(paragraph)) {
        Some(first) if bold(first) => paragraphs
            .iter()
            .position(|paragraph| !blank(paragraph) && !bold(paragraph))
            .unwrap_or(paragraphs.len()),
        _ => paragraphs.len(),
    }
}

fn free_text(shape: &Shape) -> Option<&[Paragraph]> {
    match &shape.content {
        Content::Text(paragraphs) if shape.placeholder.is_none() => Some(paragraphs),
        _ => None,
    }
}

fn blank(paragraph: &Paragraph) -> bool {
    paragraph.chars().all(char::is_whitespace)
}

/// Whether all of a paragraph's text is set bold on its runs.
fn bold(paragraph: &Paragraph) -> bool {
    paragraph
        .runs
        .iter()
        .filter(|run| !run.text.trim().is_empty())
        .all(|run| run.style.bold == Some(true))
}
