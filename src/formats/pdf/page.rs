mod initial;
mod leftward;
mod order;
mod raised;

use pdf_oxide::document::ReadingOrder;
use pdf_oxide::{PdfDocument, Result};

use super::replacement::Replacements;

use initial::Drawn;
pub(super) use leftward::leftward;

#[derive(Clone, Debug)]
pub(super) struct Span {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub font_size: f32,
    pub bold: bool,
}

impl Span {
    fn right(&self) -> f32 {
        self.x + self.width
    }

    fn top(&self) -> f32 {
        self.y + self.font_size
    }

    fn middle(&self) -> f32 {
        self.y + self.font_size / 2.0
    }
}

pub(super) fn spans(
    document: &PdfDocument,
    index: usize,
    replacements: &Replacements,
) -> Result<Vec<Span>> {
    let order = ReadingOrder::TopToBottom;
    let mut drawn = document.extract_spans_with_reading_order(index, order)?;
    replacements.apply(document, index, &mut drawn);
    let mut spans = Vec::new();
    let mut sideways = Vec::new();
    for span in drawn {
        if span.text.chars().all(blank) {
            continue;
        }
        let (leading, trailing) = blank_widths(&span.text, &span.char_widths);
        let first = (leading == 0.0 && span.char_widths.len() == span.text.chars().count())
            .then(|| span.char_widths.first().copied())
            .flatten();
        let length = (span.bbox.width - leading - trailing).max(0.0);
        let font_size = span.font_size.abs();
        let heavy = bold(&span.font_name, span.font_weight.is_bold());
        let text = clean(span.text);
        let turn = span.rotation_degrees;
        if (turn.abs() - 90.0).abs() < 1.0 {
            let up = turn > 0.0;
            let start = if up { span.bbox.y } else { -span.bbox.y } + leading;
            sideways.push(Sideways {
                up,
                x: span.bbox.x,
                start,
                end: start + length,
                font_size,
                bold: heavy,
                text,
            });
        } else {
            spans.push(Drawn {
                span: Span {
                    text,
                    x: span.bbox.x + leading,
                    y: span.bbox.y,
                    width: length,
                    font_size,
                    bold: heavy,
                },
                sequence: span.sequence,
                first,
            });
        }
    }
    let body = order::body_font_size(spans.iter().map(|drawn| &drawn.span));
    let mut spans = initial::restore(spans, body);
    raised::lower(&mut spans);
    if spans.iter().any(|span| leftward([span.text.as_str()])) {
        spans = leftward::joined(spans, document.extract_chars(index)?);
    }
    spans.extend(upright(sideways));
    Ok(order::reading_order(spans))
}

struct Sideways {
    up: bool,
    x: f32,
    start: f32,
    end: f32,
    font_size: f32,
    bold: bool,
    text: String,
}

fn upright(mut runs: Vec<Sideways>) -> Vec<Span> {
    runs.sort_unstable_by(|a, b| {
        a.up.cmp(&b.up)
            .then(a.x.total_cmp(&b.x))
            .then(a.start.total_cmp(&b.start))
    });
    let mut joined: Vec<Sideways> = Vec::new();
    for run in runs {
        match joined.last_mut() {
            Some(last)
                if last.up == run.up
                    && (last.x - run.x).abs() < 0.5
                    && run.start - last.end < 0.5 * run.font_size =>
            {
                if run.start - last.end > 0.1 * run.font_size {
                    last.text.push(' ');
                }
                last.text.push_str(&run.text);
                last.end = run.end;
            }
            _ => joined.push(run),
        }
    }
    joined
        .into_iter()
        .map(|run| Span {
            x: if run.up { run.x - run.font_size } else { run.x },
            y: if run.up { run.start } else { -run.end },
            width: run.font_size,
            font_size: run.font_size,
            bold: run.bold,
            text: run.text,
        })
        .collect()
}

fn blank(char: char) -> bool {
    char.is_whitespace() || char == '\u{ad}'
}

fn clean(mut text: String) -> String {
    if !text.is_ascii() {
        let mut clean = String::with_capacity(text.len());
        for char in text.chars() {
            match char {
                '\u{ad}' => {}
                '\u{fb00}' => clean.push_str("ff"),
                '\u{fb01}' => clean.push_str("fi"),
                '\u{fb02}' => clean.push_str("fl"),
                '\u{fb03}' => clean.push_str("ffi"),
                '\u{fb04}' => clean.push_str("ffl"),
                '\u{fb05}' | '\u{fb06}' => clean.push_str("st"),
                _ => clean.push(char),
            }
        }
        text = clean;
    }
    if text.contains(". .") && text.bytes().all(|byte| matches!(byte, b'.' | b' ')) {
        text.retain(|char| char != ' ');
    }
    text
}

fn blank_widths(text: &str, widths: &[f32]) -> (f32, f32) {
    if text.chars().count() != widths.len() {
        return (0.0, 0.0);
    }
    let leading = text
        .chars()
        .zip(widths)
        .take_while(|&(char, _)| blank(char))
        .map(|(_, width)| width)
        .sum();
    let trailing = text
        .chars()
        .rev()
        .zip(widths.iter().rev())
        .take_while(|&(char, _)| blank(char))
        .map(|(_, width)| width)
        .sum();
    (leading, trailing)
}

/// Font names are more reliable than the declared weight, which some
/// regular fonts report as bold.
fn bold(font_name: &str, declared: bool) -> bool {
    let name = font_name.to_ascii_lowercase();
    let named = |markers: &[&str]| markers.iter().any(|marker| name.contains(marker));
    named(&["bold", "black", "heavy", "demi", "cmbx"])
        || declared && !named(&["regu", "roma", "book", "light", "normal", "medium", "thin"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_span_text() {
        assert_eq!(clean("ar\u{ad}e".to_owned()), "are");
        assert_eq!(clean("\u{fb01}eld".to_owned()), "field");
        assert_eq!(clean(". . . . .".to_owned()), ".....");
        assert_eq!(clean("e. g. this".to_owned()), "e. g. this");
    }

    #[test]
    fn measures_blank_ends_of_a_span() {
        assert_eq!(
            blank_widths(" word  ", &[3.0, 5.0, 5.0, 5.0, 5.0, 3.0, 7.0]),
            (3.0, 10.0)
        );
        assert_eq!(blank_widths("word ", &[5.0]), (0.0, 0.0));
    }

    #[test]
    fn joins_and_stands_up_sideways_pieces() {
        let piece = |start: f32, length: f32, text: &str| Sideways {
            up: true,
            x: 150.0,
            start,
            end: start + length,
            font_size: 9.0,
            bold: false,
            text: text.to_owned(),
        };
        let spans = upright(vec![
            piece(597.5, 15.6, "201"),
            piece(583.9, 5.2, "0"),
            piece(612.8, 5.2, "9"),
            piece(589.0, 8.3, "1/"),
        ]);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "01/2019");
        assert!((spans[0].x - 141.0).abs() < 0.01);
        assert!((spans[0].y - 583.9).abs() < 0.01);
    }

    #[test]
    fn reads_weight_from_font_names_before_declared_weight() {
        assert!(bold("ABCDEF+Calibri-Bold", false));
        assert!(bold("CMBX12", false));
        assert!(bold("NimbusRomNo9L-Medi", true));
        assert!(!bold("URWPalladioL-Roma", true));
        assert!(!bold("Inter-Medium", true));
        assert!(!bold("Calibri", false));
    }
}
