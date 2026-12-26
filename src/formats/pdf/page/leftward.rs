use pdf_oxide::layout::TextChar;

use super::{Span, blank, clean};

/// Spans of a line further apart than this are read as pieces of their own, in ems.
const GAP_EMS: f32 = 0.9;
/// Glyphs further apart than this belong to two words, in ems.
const WORD_EMS: f32 = 0.15;
/// Ligatures of one word that are told from two letters, each doubling the readings to try.
const MAX_LIGATURES: usize = 4;
/// Bytes of a line past which it is left as it is.
const MAX_LINE_BYTES: usize = 8 << 10;

/// Whether most letters of a text belong to a script written from right to left.
pub(in crate::formats::pdf) fn leftward<'a>(texts: impl IntoIterator<Item = &'a str>) -> bool {
    let (mut leftward, mut rightward) = (0, 0);
    for char in texts.into_iter().flat_map(str::chars) {
        if right_to_left(char) {
            leftward += 1;
        } else if char.is_alphabetic() {
            rightward += 1;
        }
    }
    leftward > rightward
}

fn right_to_left(char: char) -> bool {
    matches!(char, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}')
        && char.is_alphabetic()
}

/// Whether a character is a vowel or other sign drawn on the letter before it.
fn mark(char: char) -> bool {
    matches!(char, '\u{591}'..='\u{5bd}' | '\u{5bf}'..='\u{5c7}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6ed}')
}

/// Joins the pieces of every line written from right to left into its text in reading order.
/// pdf_oxide leaves their words, and the letters of some, in the order of the page from left to
/// right. A line stays as it is when it has vowel signs, whose letters the glyphs do not tell,
/// or when its glyphs are not the letters of its text.
pub(super) fn joined(mut spans: Vec<Span>, mut glyphs: Vec<TextChar>) -> Vec<Span> {
    glyphs.retain(|glyph| glyph.rotation_degrees.abs() < 1.0);
    glyphs.sort_by(|a, b| b.origin_y.total_cmp(&a.origin_y));
    spans.sort_by(|a, b| b.y.total_cmp(&a.y));
    let mut lines: Vec<Vec<Span>> = Vec::new();
    for span in spans {
        match lines.last_mut() {
            Some(line) if line[0].y - span.y < 0.35 * line[0].font_size.min(span.font_size) => {
                line.push(span);
            }
            _ => lines.push(vec![span]),
        }
    }
    let mut out = Vec::new();
    for mut line in lines {
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        let drawn = drawn(&line, &glyphs);
        let near = |a: &Span, b: &Span| b.x - a.right() < GAP_EMS * a.font_size.max(b.font_size);
        for piece in line.chunk_by(near) {
            match piece_text(piece, &drawn) {
                Some(text) => out.push(whole(piece, text)),
                None => out.extend_from_slice(piece),
            }
        }
    }
    out
}

/// The glyphs of a line from left to right, or none when nothing in it is read leftward.
fn drawn<'a>(line: &[Span], glyphs: &'a [TextChar]) -> Vec<&'a TextChar> {
    if !line.iter().any(|span| span.text.chars().any(right_to_left)) {
        return Vec::new();
    }
    let margin = 0.05 * line[0].font_size;
    let top = line.iter().map(|span| span.y).fold(f32::MIN, f32::max) + margin;
    let bottom = line.iter().map(|span| span.y).fold(f32::MAX, f32::min) - margin;
    let from = glyphs.partition_point(|glyph| glyph.origin_y > top);
    let mut drawn: Vec<&TextChar> = glyphs[from..]
        .iter()
        .take_while(|glyph| glyph.origin_y >= bottom)
        .collect();
    drawn.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    drawn
}

fn whole(piece: &[Span], text: String) -> Span {
    let length = |span: &&Span| span.text.len();
    let main = piece.iter().max_by_key(length).unwrap_or(&piece[0]);
    let right = piece.iter().map(Span::right).fold(f32::MIN, f32::max);
    Span {
        text,
        x: piece[0].x,
        width: right - piece[0].x,
        ..main.clone()
    }
}

fn piece_text(piece: &[Span], line: &[&TextChar]) -> Option<String> {
    let texts = || piece.iter().map(|span| span.text.as_str());
    if !leftward(texts())
        || texts().flat_map(str::chars).any(mark)
        || texts().map(str::len).sum::<usize>() > MAX_LINE_BYTES
    {
        return None;
    }
    let margin = GAP_EMS / 2.0 * piece[0].font_size;
    let left = piece[0].x - margin;
    let right = piece.iter().map(Span::right).fold(f32::MIN, f32::max) + margin;
    let line = &line[line.partition_point(|glyph| middle(glyph) < left)..];
    let line = &line[..line.partition_point(|glyph| middle(glyph) <= right)];
    if line.len() > MAX_LINE_BYTES {
        return None;
    }
    let mut drawn: Vec<(char, f32)> = Vec::with_capacity(line.len());
    let mut end = f32::MAX;
    for glyph in line {
        if blank(glyph.char) || glyph.bbox.x - end > WORD_EMS * glyph.font_size {
            drawn.push((' ', 0.0));
        }
        if !blank(glyph.char) {
            drawn.push((glyph.char, glyph.bbox.width));
        }
        let right = glyph.bbox.x + glyph.bbox.width;
        end = if end == f32::MAX {
            right
        } else {
            end.max(right)
        };
    }
    let known: String = piece.iter().flat_map(|span| [&span.text, " "]).collect();
    let text = clean(read(&drawn, &known));
    same_letters(&text, &known).then_some(text)
}

fn middle(glyph: &TextChar) -> f32 {
    glyph.bbox.x + glyph.bbox.width / 2.0
}

/// Whether two texts have the same letters, however often one is that the second repeats to
/// stretch a line: overlapping strokes count once among glyphs.
fn same_letters(text: &str, known: &str) -> bool {
    let known_letters = letters(known);
    let mut rest = known_letters.iter().peekable();
    for letter in letters(text) {
        while rest
            .next_if(|&&other| other < letter && stretched(known, other))
            .is_some()
        {}
        if rest.next() != Some(&letter) {
            return false;
        }
    }
    rest.all(|&letter| stretched(known, letter))
}

fn stretched(text: &str, letter: char) -> bool {
    let run: String = std::iter::repeat_n(letter, 3).collect();
    text.contains(&run)
}

fn letters(text: &str) -> Vec<char> {
    let mut letters: Vec<char> = text.chars().filter(|char| !blank(*char)).collect();
    letters.sort_unstable();
    letters
}

/// The text of glyphs given from left to right with their widths. `known` holds its words with
/// the parts of ligatures in order, which the glyphs do not tell.
fn read(drawn: &[(char, f32)], known: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for word in drawn.rsplit(|&(char, _)| char == ' ') {
        if word.is_empty() {
            continue;
        }
        let pairs: Vec<usize> = (1..word.len()).filter(|&at| ligature(word, at)).collect();
        let readings = 1_usize << pairs.len().min(MAX_LIGATURES);
        let known_reading = (0..readings)
            .map(|kept| {
                from_right(word, |at| {
                    pairs
                        .iter()
                        .position(|&pair| pair == at)
                        .is_some_and(|pair| kept >> pair & 1 == 1)
                })
            })
            .find(|word| known.contains(word));
        words.push(known_reading.unwrap_or_else(|| from_right(word, |_| false)));
    }
    let mut text: Vec<char> = words.join(" ").chars().collect();
    let inner = |char: char| !right_to_left(char);
    let mut at = 0;
    while at < text.len() {
        let length = text[at..].iter().take_while(|&&char| inner(char)).count();
        let run = &mut text[at..at + length];
        if run.iter().any(|char| char.is_alphabetic()) {
            turn(run);
        } else {
            run.split_mut(|&char| char == ' ').for_each(turn);
        }
        at += length + 1;
    }
    let first = text
        .iter()
        .find(|char| matches!(char, '(' | ')' | '[' | ']'));
    if matches!(first, Some(')' | ']')) {
        for char in &mut text {
            *char = mirrored(*char);
        }
    }
    text.into_iter().collect()
}

/// Puts a run of numbers or words written from left to right back in that order, up to the
/// punctuation at its ends.
fn turn(run: &mut [char]) {
    let strong = |char: &char| char.is_alphanumeric() || "%$€£°".contains(*char);
    let first = run.iter().position(strong);
    let last = run.iter().rposition(strong);
    if let (Some(first), Some(last)) = (first, last) {
        run[first..=last].reverse();
    }
}

/// Whether the glyph before this one and it may be the lam and alef of one glyph.
fn ligature(word: &[(char, f32)], at: usize) -> bool {
    word[at - 1].0 == 'ل'
        && "اأإآ".contains(word[at].0)
        && (word[at - 1].1 - word[at].1).abs() < 0.01
}

/// The word from the right, with the letters of the ligatures that end at some glyphs in order.
fn from_right(word: &[(char, f32)], ligated: impl Fn(usize) -> bool) -> String {
    let mut text: Vec<char> = word.iter().rev().map(|&(char, _)| char).collect();
    for at in (1..word.len()).filter(|&at| ligated(at)) {
        text.swap(word.len() - at, word.len() - 1 - at);
    }
    text.into_iter().collect()
}

fn mirrored(char: char) -> char {
    match char {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(text: &str) -> Vec<(char, f32)> {
        text.chars()
            .enumerate()
            .map(|(index, char)| (char, index as f32))
            .collect()
    }

    #[test]
    fn reads_words_and_letters_from_the_right_and_numbers_from_the_left() {
        for (page, text) in [
            ("ד ג 2024 ב א", "א ב 2024 ג ד"),
            ("גבא 4.5% הד", "דה 4.5% אבג"),
            ("ב PDF file 2 א", "א PDF file 2 ב"),
            ("ב 10 20 א", "א 20 10 ב"),
            (".(ב) א", "א (ב)."),
            (".)ב( א", "א (ב)."),
        ] {
            assert_eq!(read(&drawn(page), ""), text, "{page}");
        }
    }

    #[test]
    fn keeps_the_parts_of_a_ligature_in_order_when_the_text_does() {
        let page = [('ض', 9.0), ('ل', 3.0), ('أ', 3.0), ('ا', 2.0)];
        assert_eq!(read(&page, "الأض"), "الأض");
        assert_eq!(read(&page, ""), "األض");
    }

    #[test]
    fn only_a_stretched_letter_may_be_missing() {
        assert!(same_letters("סאם", "סאאאאם"));
        assert!(!same_letters("סאם", "סאאם"));
        assert!(!same_letters("סם", "סאם"));
        assert!(!same_letters("סאם", "סם"));
    }

    #[test]
    fn tells_the_direction_by_most_letters() {
        assert!(leftward(["שלום PDF"]));
        assert!(!leftward(["Hello ש", "2024"]));
        assert!(!leftward([]));
    }
}
