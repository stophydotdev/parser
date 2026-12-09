use crate::{Chunk, Heading, Page, split};

/// Reads the headings of the pages' Markdown, and with `chunk_chars` splits it into chunks
/// that start at headings and stay under that many characters. Chunks cut between blocks; a
/// block longer than the limit is cut by [`split::pieces`], which repeats a table's header and
/// keeps code fenced in every piece.
pub(crate) fn sections(pages: &[Page], chunk_chars: Option<usize>) -> (Vec<Heading>, Vec<Chunk>) {
    let mut outline = Vec::new();
    let mut chunks = Vec::new();
    let mut path: Vec<(u8, String)> = Vec::new();
    let mut open: Option<Chunk> = None;
    for page in pages {
        for block in blocks(&page.markdown) {
            let heading = heading(block);
            if let Some((level, text)) = &heading {
                path.retain(|(open_level, _)| open_level < level);
                path.push((*level, text.clone()));
                outline.push(Heading {
                    level: *level,
                    text: text.clone(),
                    page: page.number,
                });
            }
            let Some(limit) = chunk_chars else {
                continue;
            };
            for (index, piece) in split::pieces(block, limit).iter().enumerate() {
                let full = open.as_ref().is_some_and(|chunk| {
                    chunk.text.chars().count() + 2 + piece.chars().count() > limit
                });
                if (heading.is_some() && index == 0) || full {
                    chunks.extend(open.take());
                }
                let chunk = open.get_or_insert_with(|| Chunk {
                    text: String::new(),
                    first_page: page.number,
                    last_page: page.number,
                    headings: path.iter().map(|(_, text)| text.clone()).collect(),
                });
                if !chunk.text.is_empty() {
                    chunk.text.push_str("\n\n");
                }
                chunk.text.push_str(piece);
                chunk.last_page = page.number;
            }
        }
    }
    chunks.extend(open);
    (outline, chunks)
}

/// Splits Markdown at blank lines that are not inside fenced code.
fn blocks(markdown: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut start = 0;
    let mut fence: Option<&str> = None;
    let mut offset = 0;
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim();
        let ticks = &trimmed[..trimmed.len() - trimmed.trim_start_matches('`').len()];
        fence = match fence {
            Some(open) if ticks.len() >= open.len() && ticks == trimmed => None,
            None if ticks.len() >= 3 => Some(ticks),
            unchanged => unchanged,
        };
        if fence.is_none() && trimmed.is_empty() {
            blocks.push(markdown[start..offset].trim());
            start = offset + line.len();
        }
        offset += line.len();
    }
    blocks.push(markdown[start..].trim());
    blocks.retain(|block| !block.is_empty());
    blocks
}

/// The level and text of an ATX heading block, with link syntax and escapes removed.
fn heading(block: &str) -> Option<(u8, String)> {
    let hashes = block.len() - block.trim_start_matches('#').len();
    let rest = block.get(hashes..)?.strip_prefix(' ')?;
    if !(1..=6).contains(&hashes) || rest.contains('\n') {
        return None;
    }
    let mut text = String::new();
    let mut chars = rest.chars();
    let mut destination = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => text.extend(chars.next()),
            ']' if chars.as_str().starts_with('(') => destination = true,
            ')' if destination => destination = false,
            '[' | '*' | '`' => {}
            _ if destination => {}
            _ => text.push(ch),
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let level = u8::try_from(hashes).ok()?;
    (!text.is_empty()).then_some((level, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(number: usize, markdown: &str) -> Page {
        Page::new(number, markdown.to_owned())
    }

    #[test]
    fn outlines_headings_with_their_pages() {
        let pages = [
            page(1, "# Report\n\nIntro.\n\n## [Methods](#m) \\& *data*"),
            page(
                2,
                "```md\n# not a heading\n```\n\n\\# not either\n\n### Deep",
            ),
        ];
        let (outline, chunks) = sections(&pages, None);
        let found: Vec<_> = outline
            .iter()
            .map(|heading| (heading.level, heading.text.as_str(), heading.page))
            .collect();
        assert_eq!(
            found,
            [(1, "Report", 1), (2, "Methods & data", 1), (3, "Deep", 2)]
        );
        assert!(chunks.is_empty());
    }

    #[test]
    fn chunks_start_at_headings_and_carry_pages_and_path() {
        let pages = [
            page(1, "# Report\n\nOne.\n\n## Results\n\nTwo."),
            page(2, "Three.\n\n```\na\n\nb\n```\n\n# Annex\n\nFour."),
        ];
        let (_, chunks) = sections(&pages, Some(1000));
        let found: Vec<_> = chunks
            .iter()
            .map(|chunk| {
                (
                    chunk.text.as_str(),
                    chunk.first_page,
                    chunk.last_page,
                    chunk.headings.join(" > "),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("# Report\n\nOne.", 1, 1, "Report".to_owned()),
                (
                    "## Results\n\nTwo.\n\nThree.\n\n```\na\n\nb\n```",
                    1,
                    2,
                    "Report > Results".to_owned()
                ),
                ("# Annex\n\nFour.", 2, 2, "Annex".to_owned()),
            ]
        );
    }

    #[test]
    fn a_table_longer_than_the_limit_splits_into_tables_under_its_heading() {
        let rows: String = (0..100).map(|n| format!("\n| item {n} | {n} |")).collect();
        let markdown = format!("# Prices\n\n| item | price |\n| --- | --- |{rows}");
        let (_, chunks) = sections(&[page(1, &markdown)], Some(200));
        assert!(chunks.len() > 5);
        for chunk in &chunks {
            assert!(chunk.text.chars().count() <= 200, "{}", chunk.text);
            assert_eq!(chunk.headings, ["Prices"]);
        }
        assert!(
            chunks[1..]
                .iter()
                .all(|chunk| chunk.text.starts_with("| item | price |\n| --- | --- |\n"))
        );
    }

    #[test]
    fn chunks_stay_under_the_limit_between_blocks() {
        let text = (0..10)
            .map(|n| format!("Paragraph {n} text."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let (_, chunks) = sections(&[page(1, &text)], Some(45));
        assert_eq!(chunks.len(), 5);
        assert!(chunks.iter().all(|chunk| chunk.text.chars().count() <= 45));
        assert_eq!(
            chunks
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
            text
        );
    }
}
