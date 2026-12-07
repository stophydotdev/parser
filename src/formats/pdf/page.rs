mod order;

use pdf_oxide::document::ReadingOrder;
use pdf_oxide::{PdfDocument, Result};

/// A run of text with one font, in PDF user space.
#[derive(Clone, Debug)]
pub(super) struct Span {
    pub text: String,
    pub x: f32,
    /// The baseline.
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

/// The page's text spans in reading order.
pub(super) fn spans(document: &PdfDocument, index: usize) -> Result<Vec<Span>> {
    let mut spans = Vec::new();
    let mut sideways = Vec::new();
    for span in document.extract_spans_with_reading_order(index, ReadingOrder::TopToBottom)? {
        if span.text.chars().all(blank) {
            continue;
        }
        let (leading, trailing) = blank_widths(&span.text, &span.char_widths);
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
            spans.push(Span {
                text,
                x: span.bbox.x + leading,
                y: span.bbox.y,
                width: length,
                font_size,
                bold: heavy,
            });
        }
    }
    spans.extend(upright(sideways));
    Ok(order::reading_order(spans))
}

/// A run of text turned a quarter turn, measured along its own direction.
struct Sideways {
    /// Reads bottom to top.
    up: bool,
    x: f32,
    start: f32,
    end: f32,
    font_size: f32,
    bold: bool,
    text: String,
}

/// Joins the pieces of each sideways run and stands it upright at its foot, so
/// rotated axis labels read in a row and a margin stamp stays out of the text.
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

/// Whitespace, or a soft hyphen, which marks a possible break and prints nothing.
fn blank(char: char) -> bool {
    char.is_whitespace() || char == '\u{ad}'
}

/// Drops soft hyphens, spells out ligatures, writes typographic quotes, dashes
/// and ellipses in ASCII, and closes up dot leaders.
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
                '\u{2018}' | '\u{2019}' => clean.push('\''),
                '\u{201c}' | '\u{201d}' => clean.push('"'),
                '\u{2013}' | '\u{2014}' | '\u{2212}' => clean.push('-'),
                '\u{2026}' => clean.push_str("..."),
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

/// The advance of blank characters at each end of a span. Justified text
/// stretches trailing spaces into the gutter.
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
        assert_eq!(
            clean("\u{201c}it\u{2019}s 1\u{2013}2\u{2026}\u{201d}".to_owned()),
            "\"it's 1-2...\""
        );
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
