/// Splits a Markdown block longer than `limit` characters into pieces of at most `limit`
/// characters, between lines where it can. Each piece of a table repeats its header row and
/// separator, and each piece of fenced code keeps its fences, so every piece still renders as
/// what it was. A line longer than a piece's room splits at whitespace, or between characters
/// when a word alone is too long.
pub(crate) fn pieces(block: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    if chars(block) <= limit {
        return vec![block.to_owned()];
    }
    let lines: Vec<&str> = block.lines().collect();
    let (mut head, mut body, mut tail) = frame(&lines);
    let mut framing: usize = head.iter().chain(tail).map(|line| chars(line) + 1).sum();
    if framing * 2 > limit {
        (head, body, tail, framing) = (&[], &lines, &[], 0);
    }
    let room = limit - framing;
    let mut bodies: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut used = 0;
    for line in body {
        let length = chars(line);
        if length > room {
            bodies.extend((!current.is_empty()).then(|| std::mem::take(&mut current)));
            let mut parts = fit(line, room);
            current = parts.pop().unwrap_or_default();
            used = chars(&current);
            bodies.extend(parts);
            continue;
        }
        if !current.is_empty() && used + 1 + length > room {
            bodies.push(std::mem::take(&mut current));
            used = 0;
        }
        if !current.is_empty() {
            current.push('\n');
            used += 1;
        }
        current.push_str(line);
        used += length;
    }
    bodies.extend((!current.is_empty()).then_some(current));
    bodies
        .iter()
        .map(|body| {
            let mut piece: Vec<&str> = head.to_vec();
            piece.push(body);
            piece.extend(tail);
            piece.join("\n")
        })
        .collect()
}

/// The lines every piece repeats around its share of the body: a table's header row and
/// separator, or the fences of fenced code.
fn frame<'a, 'b>(lines: &'b [&'a str]) -> (&'b [&'a str], &'b [&'a str], &'b [&'a str]) {
    let separator = |line: &str| {
        line.starts_with('|') && line.chars().all(|ch| matches!(ch, '|' | '-' | ':' | ' '))
    };
    let fence = |line: &str| line.trim_start().starts_with("```");
    match lines {
        [header, rule, ..] if lines.len() > 2 && header.starts_with('|') && separator(rule) => {
            (&lines[..2], &lines[2..], &[])
        }
        [open, .., close] if lines.len() > 2 && fence(open) && fence(close) => (
            &lines[..1],
            &lines[1..lines.len() - 1],
            &lines[lines.len() - 1..],
        ),
        _ => (&[], lines, &[]),
    }
}

/// A line in parts of at most `room` characters, split at spaces, and between characters
/// where a word alone is longer than `room`.
fn fit(line: &str, room: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut used = 0;
    for word in line.split(' ') {
        let length = chars(word);
        if !current.is_empty() && used + 1 + length > room {
            parts.push(std::mem::take(&mut current));
            used = 0;
        }
        if length > room {
            parts.extend((!current.is_empty()).then(|| std::mem::take(&mut current)));
            let letters: Vec<char> = word.chars().collect();
            let mut slices: Vec<String> = letters.chunks(room).map(String::from_iter).collect();
            current = slices.pop().unwrap_or_default();
            used = chars(&current);
            parts.extend(slices);
            continue;
        }
        if !current.is_empty() {
            current.push(' ');
            used += 1;
        }
        current.push_str(word);
        used += length;
    }
    parts.extend((!current.is_empty()).then_some(current));
    parts
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_within_the_limit_is_one_piece() {
        assert_eq!(pieces("short", 10), ["short"]);
    }

    #[test]
    fn a_long_table_repeats_its_header_in_every_piece() {
        let rows: Vec<String> = (0..40)
            .map(|n| format!("| row {n} | {} |", n * n))
            .collect();
        let table = format!("| name | square |\n| --- | --- |\n{}", rows.join("\n"));
        let found = pieces(&table, 120);
        assert!(found.len() > 1);
        for piece in &found {
            assert!(chars(piece) <= 120, "{piece}");
            assert!(piece.starts_with("| name | square |\n| --- | --- |\n| row "));
        }
        let body: Vec<&str> = found
            .iter()
            .flat_map(|piece| piece.lines().skip(2))
            .collect();
        assert_eq!(body, rows);
    }

    #[test]
    fn long_fenced_code_keeps_its_fences_in_every_piece() {
        let lines: Vec<String> = (0..30).map(|n| format!("let value_{n} = {n};")).collect();
        let code = format!("```rust\n{}\n```", lines.join("\n"));
        let found = pieces(&code, 100);
        assert!(found.len() > 1);
        for piece in &found {
            assert!(chars(piece) <= 100, "{piece}");
            assert!(
                piece.starts_with("```rust\n") && piece.ends_with("\n```"),
                "{piece}"
            );
        }
        let body: Vec<&str> = found
            .iter()
            .flat_map(|piece| piece.lines().skip(1).take(piece.lines().count() - 2))
            .collect();
        assert_eq!(body, lines);
    }

    #[test]
    fn a_long_paragraph_splits_at_whitespace_and_keeps_every_word() {
        let paragraph = (0..200)
            .map(|n| format!("word{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let found = pieces(&paragraph, 50);
        assert!(found.iter().all(|piece| chars(piece) <= 50));
        assert_eq!(found.join(" "), paragraph);
    }

    #[test]
    fn a_word_longer_than_the_limit_splits_between_characters() {
        let word = "é".repeat(25);
        let found = pieces(&word, 10);
        assert_eq!(found, ["é".repeat(10), "é".repeat(10), "é".repeat(5)]);
    }

    #[test]
    fn a_table_row_longer_than_its_room_still_fits_the_limit() {
        let table = format!("| a |\n| --- |\n| {} |", "x".repeat(300));
        let found = pieces(&table, 64);
        assert!(found.iter().all(|piece| chars(piece) <= 64));
        assert_eq!(found.concat().matches('x').count(), 300);
    }
}
