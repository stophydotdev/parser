use super::Span;

const LARGER: f32 = 2.0;

/// A span as pdf_oxide returns it, with its place in the content stream.
pub(super) struct Drawn {
    pub span: Span,
    pub sequence: usize,
    /// The width of the first character, when every character's width is known.
    pub first: Option<f32>,
}

/// Puts a large initial letter that hangs over several lines back in front of the first of them.
/// pdf_oxide joins the letter to the last of those lines and moves the others onto its baseline.
pub(super) fn restore(mut drawn: Vec<Drawn>, body: f32) -> Vec<Span> {
    for index in 0..drawn.len() {
        if let Some(width) = initial(&drawn[index], body) {
            hang(&mut drawn, index, width, body);
        }
    }
    drawn
        .into_iter()
        .map(|drawn| drawn.span)
        .filter(|span| !span.text.is_empty())
        .collect()
}

/// The width of the initial that a span starts with.
fn initial(drawn: &Drawn, body: f32) -> Option<f32> {
    let span = &drawn.span;
    let mut chars = span.text.trim().chars();
    if span.font_size < body * LARGER || !chars.next().is_some_and(char::is_uppercase) {
        return None;
    }
    let rest = chars.count();
    if rest == 0 {
        return Some(span.width);
    }
    let first = drawn.first?;
    ((span.width - first) / (rest as f32) < span.font_size * 0.2).then_some(first)
}

fn hang(drawn: &mut [Drawn], index: usize, width: f32, body: f32) {
    let letter = drawn[index].span.clone();
    let right = letter.x + width;
    let Some(leading) = drawn
        .iter()
        .map(|other| &other.span)
        .filter(|other| (other.x - letter.x).abs() < body && other.y < letter.y - 0.5)
        .map(|other| letter.y - other.y)
        .min_by(f32::total_cmp)
        .filter(|&leading| leading < body * 2.5)
    else {
        return;
    };
    let height = letter.font_size;
    let beside = |span: &Span| {
        span.font_size < body * 1.5
            && span.x >= right - body * 0.5
            && span.y > letter.y - 0.5
            && span.y < letter.y + height
    };
    let text = letter.text.trim();
    let split = text.chars().next().map_or(0, char::len_utf8);
    let (cap, tail) = text.split_at(split);
    let tail = (!tail.is_empty()).then(|| Span {
        text: tail.to_owned(),
        x: right,
        width: letter.width - width,
        font_size: body,
        ..letter.clone()
    });

    let mut moved: Vec<(usize, f32, f32)> = drawn
        .iter()
        .enumerate()
        .filter(|(other, drawn)| {
            *other != index && beside(&drawn.span) && (drawn.span.y - letter.y).abs() < 0.5
        })
        .map(|(other, drawn)| (other, drawn.span.x, drawn.span.width))
        .chain(tail.as_ref().map(|tail| (index, tail.x, tail.width)))
        .collect();
    moved.sort_by_key(|&(other, ..)| drawn[other].sequence);
    let mut line = 0;
    let mut lines = Vec::with_capacity(moved.len());
    for (at, &(_, x, _)) in moved.iter().enumerate() {
        line += usize::from(at > 0 && x < moved[at - 1].1 + moved[at - 1].2 / 2.0);
        lines.push(line);
    }
    let raised = |line: usize, from: usize| letter.y + leading * (line - from) as f32;
    if raised(line, 0) > letter.y + height {
        return;
    }
    let placed: Vec<(usize, f32)> = moved
        .iter()
        .zip(&lines)
        .map(|(&(other, ..), &from)| (other, raised(line, from)))
        .collect();

    let top = drawn
        .iter()
        .enumerate()
        .filter(|(other, drawn)| *other != index && beside(&drawn.span))
        .map(|(other, drawn)| (other, drawn.span.x, drawn.span.y))
        .chain(tail.as_ref().map(|tail| (index, tail.x, tail.y)))
        .map(|(other, x, y)| {
            let y = placed
                .iter()
                .find(|&&(moved, _)| moved == other)
                .map_or(y, |&(_, y)| y);
            (other, x, y)
        })
        .filter(|&(_, x, _)| x < right + body * 1.5)
        .max_by(|a, b| a.2.total_cmp(&b.2).then(b.1.total_cmp(&a.1)));
    let Some((top, _, highest)) = top.filter(|&(_, _, y)| y > letter.y + body * 0.5) else {
        return;
    };
    let cap = cap.to_owned();
    drawn[index].span = tail.unwrap_or(Span {
        text: String::new(),
        ..letter.clone()
    });
    for (other, y) in placed {
        drawn[other].span.y = y;
    }
    let first = &mut drawn[top].span;
    first.text.insert_str(0, &cap);
    first.width += first.x - letter.x;
    first.x = letter.x;
    first.y = highest;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(text: &str, x: f32, y: f32, width: f32, font_size: f32, sequence: usize) -> Drawn {
        Drawn {
            span: Span {
                text: text.to_owned(),
                x,
                y,
                width,
                font_size,
                bold: false,
            },
            sequence,
            first: Some(33.0),
        }
    }

    fn restored(spans: Vec<Drawn>) -> Vec<(String, f32, f32)> {
        let mut spans: Vec<_> = restore(spans, 10.0)
            .into_iter()
            .map(|span| (span.text, span.x, span.y))
            .collect();
        spans.sort_by(|a, b| b.2.total_cmp(&a.2));
        spans
    }

    #[test]
    fn an_initial_joined_to_its_last_line_returns_to_its_first() {
        let spans = vec![
            drawn("his collection of six", 99.0, 451.0, 280.0, 10.0, 1),
            drawn("Tbroad variety of stories", 66.0, 424.0, 153.0, 53.0, 0),
            drawn("of those stories", 99.0, 424.0, 280.0, 10.0, 3),
            drawn("tales, and stories", 66.0, 410.5, 310.0, 10.0, 4),
        ];
        assert_eq!(
            restored(spans),
            [
                ("This collection of six".to_owned(), 66.0, 451.0),
                ("broad variety of stories".to_owned(), 99.0, 437.5),
                ("of those stories".to_owned(), 99.0, 424.0),
                ("tales, and stories".to_owned(), 66.0, 410.5),
            ]
        );
    }

    #[test]
    fn a_separate_initial_joins_the_first_line_beside_it() {
        let spans = vec![
            drawn("O", 66.0, 424.0, 33.0, 40.0, 0),
            drawn("nce upon a time", 100.0, 437.5, 280.0, 10.0, 1),
            drawn("there was a page", 100.0, 424.0, 280.0, 10.0, 2),
            drawn("that began", 66.0, 410.5, 310.0, 10.0, 3),
        ];
        assert_eq!(
            restored(spans)[0],
            ("Once upon a time".to_owned(), 66.0, 437.5)
        );
    }

    #[test]
    fn large_titles_stay_as_drawn() {
        let title = |text: &str| {
            vec![
                drawn(text, 66.0, 500.0, 300.0, 24.0, 0),
                drawn("Body text runs here", 66.0, 480.0, 310.0, 10.0, 1),
            ]
        };
        for text in ["The Lost Homeland", "A"] {
            assert_eq!(restored(title(text))[0].0, text);
        }
    }
}
