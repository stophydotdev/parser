use std::collections::{BTreeSet, HashMap};

use super::lines::{Line, TextLine, half_point};

const LARGER: f32 = 1.15;
const MAX_LINES: usize = 3;
const MAX_CHARS: usize = 150;

/// How much text of each style a page has, and the sizes of its lines, in half points.
#[derive(Debug, Default)]
pub(super) struct Styles {
    chars: HashMap<(u32, bool), usize>,
    sizes: BTreeSet<u32>,
}

impl Styles {
    pub fn new(lines: &[Line]) -> Self {
        let mut styles = Self::default();
        for span in lines.iter().flat_map(|line| &line.spans) {
            let style = (half_points(span.font_size), span.bold);
            *styles.chars.entry(style).or_default() += span.text.chars().count();
        }
        styles
    }

    pub fn add_sizes(&mut self, lines: &[TextLine]) {
        let worded = lines
            .iter()
            .filter(|line| line.text.chars().any(char::is_alphabetic));
        self.sizes
            .extend(worded.map(|line| half_points(line.font_size)));
    }
}

fn half_points(size: f32) -> u32 {
    (half_point(size) * 2.0) as u32
}

#[derive(Debug)]
pub(super) struct Fonts {
    body: f32,
    body_bold: bool,
    tiers: Vec<f32>,
}

impl Fonts {
    pub fn new<'a>(pages: impl Iterator<Item = &'a Styles>) -> Self {
        let mut all = Styles::default();
        for page in pages {
            for (&style, chars) in &page.chars {
                *all.chars.entry(style).or_default() += chars;
            }
            all.sizes.extend(&page.sizes);
        }
        let ((size, body_bold), _) = all
            .chars
            .into_iter()
            .max_by_key(|&(style, chars)| (chars, style))
            .unwrap_or_default();
        let body = size as f32 / 2.0;
        let sizes = all.sizes.iter().rev().map(|&size| size as f32 / 2.0);
        Self {
            body,
            body_bold,
            tiers: sizes.filter(|&size| size >= body * LARGER).collect(),
        }
    }

    fn level(&self, size: f32) -> u8 {
        let tier = self.tiers.iter().take_while(|&&tier| tier > size).count();
        u8::try_from(tier + 1).unwrap_or(u8::MAX).min(6)
    }
}

#[derive(Debug)]
pub(super) struct Heading {
    pub first: usize,
    pub last: usize,
    pub level: u8,
}

pub(super) fn detect(lines: &[TextLine], fonts: &Fonts, page: Option<(f32, f32)>) -> Vec<Heading> {
    if fonts.body <= 0.0 {
        return Vec::new();
    }
    let candidates: Vec<bool> = lines
        .iter()
        .map(|line| candidate(line, fonts, page))
        .collect();
    let mut headings = Vec::new();
    let mut first = 0;
    while first < lines.len() {
        if !candidates[first] {
            first += 1;
            continue;
        }
        let size = lines[first].font_size;
        let run = lines[first..]
            .iter()
            .zip(&candidates[first..])
            .take_while(|&(line, &candidate)| candidate && line.font_size == size)
            .count();
        if run > MAX_LINES {
            first += run;
            continue;
        }
        let last = first
            + lines[first..first + run]
                .iter()
                .skip(1)
                .take_while(|line| !line.breaks)
                .count();
        let text = lines[first..=last]
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let larger = size >= fonts.body * LARGER || label(&text);
        let starts_paragraph = first == 0 || lines[first].breaks || candidates[first - 1];
        if text.chars().count() <= MAX_CHARS
            && !text.starts_with(char::is_lowercase)
            && !text.contains("://")
            && (larger || starts_paragraph && !text.ends_with('.'))
        {
            headings.push(Heading {
                first,
                last,
                level: fonts.level(size),
            });
            if contents(&text) {
                break;
            }
        }
        first = last + 1;
    }
    headings
}

fn candidate(line: &TextLine, fonts: &Fonts, page: Option<(f32, f32)>) -> bool {
    let text = line.text.as_str();
    if !text.chars().any(char::is_alphabetic)
        || caption(text)
        || text.starts_with([
            '•', '●', '▪', '◦', '■', '□', '➢', '⮚', '✓', '✔', '►', '▶', '-', '–', '—', '*', '·',
        ])
        || page.is_some_and(|page| in_margin(line, page))
        || line.spread
    {
        return false;
    }
    let size = line.font_size;
    label(text)
        || size >= fonts.body * LARGER
        || size >= fonts.body * 0.95 && !fonts.body_bold && line.bold
}

fn in_margin(line: &TextLine, (bottom, top): (f32, f32)) -> bool {
    let height = top - bottom;
    let from_top = (top - line.y) / height;
    height > 0.0 && !(0.085..=0.88).contains(&from_top)
}

fn caption(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let first = words.next().unwrap_or_default().to_lowercase();
    let kind = first.trim_end_matches(['.', ':']);
    let colon = first.ends_with(':');
    let kinds = [
        "figure", "fig", "table", "tab", "diagram", "chart", "graph", "exhibit", "map", "photo",
        "image", "box", "plate", "scheme",
    ];
    colon && ["source", "sources", "note", "notes"].contains(&kind)
        || kinds.contains(&kind) && (colon || words.next().is_some_and(numbered))
}

fn numbered(word: &str) -> bool {
    let word = word.trim_end_matches(['.', ':']);
    word.starts_with(|c: char| c.is_ascii_digit())
        || !word.is_empty() && word.chars().all(|c| "ivxIVX".contains(c))
        || word
            .chars()
            .nth(1)
            .is_some_and(|c| c.is_ascii_digit() || c == '.')
}

fn contents(text: &str) -> bool {
    text.eq_ignore_ascii_case("contents") || text.eq_ignore_ascii_case("table of contents")
}

fn label(text: &str) -> bool {
    let mut words = text.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some(word), number, None)
            if ["chapter", "part", "appendix"].contains(&word.to_lowercase().as_str()) =>
        {
            number.is_some_and(|number| {
                let number = number.trim_end_matches('.');
                number.chars().all(|c| c.is_ascii_digit())
                    || number.chars().all(|c| "ivxlcIVXLC".contains(c))
                    || number.len() == 1 && number.chars().all(|c| c.is_ascii_alphabetic())
            })
        }
        _ => contents(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::pdf::page::Span;

    fn line(text: &str, y: f32, size: f32, bold: bool, breaks: bool) -> Line {
        Line {
            spans: vec![Span {
                text: text.to_owned(),
                x: 72.0,
                y,
                width: 300.0,
                font_size: size,
                bold,
            }],
            text: text.to_owned(),
            breaks,
        }
    }

    fn body(text: &str, y: f32) -> Line {
        line(text, y, 10.0, false, false)
    }

    const PAGE: Option<(f32, f32)> = Some((0.0, 792.0));
    const PARAGRAPH: &str =
        "Body text runs across the page in a regular weight, long enough to dominate";

    fn headings(lines: Vec<Line>) -> Vec<(usize, usize, u8)> {
        let mut styles = Styles::new(&lines);
        let lines: Vec<TextLine> = lines.into_iter().map(TextLine::from).collect();
        styles.add_sizes(&lines);
        detect(&lines, &Fonts::new([styles].iter()), PAGE)
            .into_iter()
            .map(|heading| (heading.first, heading.last, heading.level))
            .collect()
    }

    #[test]
    fn ranks_larger_fonts_above_bold_body_text() {
        let lines = vec![
            line("Chapter Title", 700.0, 20.0, true, false),
            body(PARAGRAPH, 670.0),
            line("1.1 Section", 640.0, 14.0, true, true),
            body(PARAGRAPH, 620.0),
            line("Run-in topic", 600.0, 10.0, true, true),
            body(PARAGRAPH, 588.0),
        ];
        assert_eq!(headings(lines), [(0, 0, 1), (2, 2, 2), (4, 4, 3)]);
    }

    #[test]
    fn joins_wrapped_heading_lines() {
        let lines = vec![
            line("Restrictions on Land Ownership", 700.0, 20.0, true, false),
            line("in Selected Jurisdictions", 680.0, 20.0, true, false),
            body(PARAGRAPH, 650.0),
        ];
        assert_eq!(headings(lines), [(0, 1, 1)]);
    }

    #[test]
    fn skips_captions_margins_bullets_and_bold_sentences() {
        let lines = vec![
            line("Running Header", 760.0, 10.0, true, false),
            body(PARAGRAPH, 700.0),
            line("Figure 3.1: Status of operations", 680.0, 10.0, true, true),
            body(PARAGRAPH, 660.0),
            line("• Bold bullet", 640.0, 10.0, true, true),
            body(PARAGRAPH, 620.0),
            line("Bold lead sentence.", 600.0, 10.0, true, true),
            body(PARAGRAPH, 588.0),
            line("Bold words inside a paragraph", 576.0, 10.0, true, false),
            body(PARAGRAPH, 564.0),
            line("Table: Registered observers", 552.0, 10.0, true, true),
            body(PARAGRAPH, 540.0),
            line("continued from a bold line", 528.0, 10.0, true, true),
            body(PARAGRAPH, 516.0),
            line("42", 400.0, 30.0, true, true),
            line("ASEAN Migration Outlook", 40.0, 10.0, true, true),
        ];
        assert_eq!(headings(lines), []);
    }

    #[test]
    fn skips_runs_of_emphasized_lines() {
        let quote = [
            "There were instances when women",
            "were humiliated in public and on",
            "social media after they were labelled",
            "as part of the community",
        ];
        let mut lines = vec![body(PARAGRAPH, 700.0)];
        lines.extend(
            quote
                .iter()
                .zip([600.0, 583.0, 566.0, 549.0])
                .map(|(text, y)| line(text, y, 10.0, true, true)),
        );
        lines.push(body(PARAGRAPH, 520.0));
        assert_eq!(headings(lines), []);
    }

    #[test]
    fn stops_after_a_table_of_contents_title() {
        let lines = vec![
            line("Contents", 700.0, 10.0, false, false),
            line("Introduction", 680.0, 12.0, false, true),
            line("Part I: Methods", 660.0, 12.0, false, true),
            body(PARAGRAPH, 640.0),
        ];
        assert_eq!(headings(lines), [(0, 0, 2)]);
    }
}
