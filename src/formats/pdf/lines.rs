use super::page::{Span, leftward};

#[derive(Debug)]
pub(super) struct Line {
    pub spans: Vec<Span>,
    pub text: String,
    pub breaks: bool,
}

/// What a line's Markdown is written from, once its tables are found.
#[derive(Debug)]
pub(super) struct TextLine {
    pub text: String,
    pub breaks: bool,
    /// The size of most of its characters, to half a point.
    pub font_size: f32,
    pub bold: bool,
    pub y: f32,
    /// Whether a wide gap parts its text.
    pub spread: bool,
}

impl From<Line> for TextLine {
    fn from(mut line: Line) -> Self {
        let font_size = line.font_size();
        let gap = font_size.max(1.0) * 3.0;
        let apart = |pair: &[Span]| pair[1].x - (pair[0].x + pair[0].width) >= gap;
        line.text.shrink_to_fit();
        Self {
            breaks: line.breaks,
            font_size,
            bold: line.is_bold(),
            y: line.spans.first().map_or(0.0, |span| span.y),
            spread: line.spans.windows(2).any(apart),
            text: line.text,
        }
    }
}

impl Line {
    fn font_size(&self) -> f32 {
        let mut sizes: Vec<(f32, usize)> = Vec::new();
        for span in &self.spans {
            let size = half_point(span.font_size);
            let chars = span.text.chars().count();
            match sizes.iter_mut().find(|(known, _)| *known == size) {
                Some((_, total)) => *total += chars,
                None => sizes.push((size, chars)),
            }
        }
        sizes
            .into_iter()
            .max_by_key(|&(_, chars)| chars)
            .map_or(0.0, |(size, _)| size)
    }

    fn is_bold(&self) -> bool {
        let (bold, total) = self.spans.iter().fold((0, 0), |(bold, total), span| {
            let chars = span.text.chars().count();
            (bold + if span.bold { chars } else { 0 }, total + chars)
        });
        bold * 20 >= total * 19
    }
}

pub(super) fn half_point(size: f32) -> f32 {
    (size * 2.0).round() / 2.0
}

pub(super) fn lines(spans: Vec<Span>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut trailing_space = false;
    for mut span in spans {
        let trimmed = span.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let leading_space = span.text.starts_with(char::is_whitespace);
        let next_trailing_space = span.text.ends_with(char::is_whitespace);
        span.text = trimmed.to_owned();
        let separator =
            lines.last().and_then(|line| line.spans.last()).map(|last| {
                match separator(last, &span) {
                    Separator::None if trailing_space || leading_space => Separator::Space,
                    separator => separator,
                }
            });
        trailing_space = next_trailing_space;
        match (separator, lines.last_mut()) {
            (Some(separator @ (Separator::None | Separator::Space)), Some(line)) => {
                if separator == Separator::Space {
                    line.text.push(' ');
                }
                line.text.push_str(&span.text);
                line.spans.push(span);
            }
            _ => lines.push(Line {
                text: span.text.clone(),
                spans: vec![span],
                breaks: separator == Some(Separator::Paragraph),
            }),
        }
    }
    lines
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Separator {
    None,
    Space,
    Line,
    Paragraph,
}

fn separator(last: &Span, next: &Span) -> Separator {
    let font_size = last.font_size.max(next.font_size).max(1.0);
    let gap = if next.x < last.x && leftward([last.text.as_str(), next.text.as_str()]) {
        last.x - (next.x + next.width)
    } else {
        next.x - (last.x + last.width)
    };
    let vertical = (last.y - next.y).abs();
    if vertical > font_size * 1.6 || (vertical > font_size * 0.35 && gap > font_size * 2.0) {
        Separator::Paragraph
    } else if vertical > font_size * 0.35 {
        Separator::Line
    } else if gap > font_size * 0.1 {
        Separator::Space
    } else {
        Separator::None
    }
}
