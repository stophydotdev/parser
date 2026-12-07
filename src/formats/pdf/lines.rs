use super::page::Span;

/// Spans that read as one line of text.
#[derive(Debug)]
pub(super) struct Line {
    pub spans: Vec<Span>,
    pub text: String,
    /// The line starts a new paragraph.
    pub breaks: bool,
}

/// Groups reading-ordered spans into lines.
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
    let gap = next.x - (last.x + last.width);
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
