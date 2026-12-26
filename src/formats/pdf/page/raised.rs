use super::Span;

/// The most characters a raised run may hold, so that text beside a drop cap is not one.
const LONGEST: usize = 8;

/// Puts superscripts on the line of the text they follow, so they do not start their own.
pub(super) fn lower(spans: &mut [Span]) {
    let mut base: Option<(f32, f32)> = None;
    let mut end = 0.0;
    for span in spans {
        if let Some((y, size)) = base
            && (span.x - end).abs() < size * 0.25
            && span.font_size < size * 0.85
            && (y - size * 0.35..y + size * 0.6).contains(&span.y)
            && span.text.trim().chars().count() <= LONGEST
        {
            span.y = span.y.min(y);
        } else {
            base = Some((span.y, span.font_size));
        }
        end = span.right();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heights(spans: &[(&str, f32, f32, f32, f32)]) -> Vec<f32> {
        let mut spans: Vec<Span> = spans
            .iter()
            .map(|&(text, x, y, width, font_size)| Span {
                text: text.to_owned(),
                x,
                y,
                width,
                font_size,
                bold: false,
            })
            .collect();
        lower(&mut spans);
        spans.iter().map(|span| span.y).collect()
    }

    #[test]
    fn a_superscript_after_a_subscript_joins_their_line() {
        let spans = [
            ("Investments r", 61.6, 726.6, 383.0, 10.0),
            ("t", 444.5, 725.4, 3.4, 8.0),
            ("p", 447.9, 731.5, 5.5, 8.0),
            ("and", 456.1, 726.6, 97.1, 10.0),
        ];
        assert_eq!(heights(&spans), [726.6, 725.4, 726.6, 726.6]);
    }

    #[test]
    fn text_that_only_looks_raised_stays() {
        let apart = [
            ("Total", 50.0, 100.0, 30.0, 10.0),
            ("1", 95.0, 104.0, 4.0, 7.0),
        ];
        assert_eq!(heights(&apart), [100.0, 104.0]);
        let drop_cap = [
            ("T", 50.0, 100.0, 20.0, 24.0),
            ("he first line", 71.0, 112.0, 90.0, 10.0),
        ];
        assert_eq!(heights(&drop_cap), [100.0, 112.0]);
    }
}
