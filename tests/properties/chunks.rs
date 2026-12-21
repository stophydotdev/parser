//! Chunks stay within `chunk_chars` and lose nothing (#66).

use proptest::prelude::*;
use stophy_parser::{Format, ParseOptions};

use super::{as_format, parsed};

fn block() -> impl Strategy<Value = String> {
    prop_oneof![
        prop::collection::vec("[a-z]{1,12}", 1..80).prop_map(|words| words.join(" ")),
        "[a-z]{40,300}",
        (1..4usize, 1..30usize).prop_flat_map(|(columns, rows)| {
            prop::collection::vec(prop::collection::vec("[a-z]{1,15}", columns), rows + 1).prop_map(
                move |rows| {
                    let line = |row: &Vec<String>| format!("| {} |", row.join(" | "));
                    let mut lines = vec![line(&rows[0]), format!("|{}", " --- |".repeat(columns))];
                    lines.extend(rows[1..].iter().map(line));
                    lines.join("\n")
                },
            )
        }),
        prop::collection::vec("[a-z(){};=]{1,40}", 1..30)
            .prop_map(|lines| format!("```\n{}\n```", lines.join("\n"))),
        ("[a-z]{1,20}", 1..4usize)
            .prop_map(|(text, level)| format!("{} {text}", "#".repeat(level))),
    ]
}

/// Whether `needle`'s characters appear in `haystack` in the same order.
fn subsequence(needle: impl Iterator<Item = char>, haystack: impl Iterator<Item = char>) -> bool {
    let mut haystack = haystack;
    needle
        .into_iter()
        .all(|ch| haystack.any(|found| found == ch))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn every_chunk_fits_and_together_they_keep_every_character(
        blocks in prop::collection::vec(block(), 1..12),
        limit in 8..400usize,
    ) {
        let text = blocks.join("\n\n");
        let options = ParseOptions {
            chunk_chars: Some(limit),
            ..as_format(Format::Markdown)
        };
        let document = parsed(text.as_bytes(), options);
        let page: String = document.pages.iter().map(|page| page.markdown.as_str()).collect();
        for chunk in &document.chunks {
            prop_assert!(chunk.text.chars().count() <= limit, "{limit}: {:?}", chunk.text);
        }
        let chunked: String = document.chunks.iter().map(|chunk| chunk.text.as_str()).collect();
        let visible = |text: &str| text.chars().filter(|ch| !ch.is_whitespace()).collect::<Vec<_>>();
        prop_assert!(
            subsequence(visible(&page).into_iter(), visible(&chunked).into_iter()),
            "chunks lost text at limit {limit}"
        );
    }
}
