use crate::model::{Block, ListItem};

/// Renders blocks as GitHub-flavored Markdown.
pub(crate) fn markdown(blocks: &[Block]) -> String {
    let mut output = String::new();
    for block in blocks {
        if !output.is_empty() {
            output.push_str("\n\n");
        }
        match block {
            Block::Heading { level, text } => {
                output.extend(std::iter::repeat_n('#', usize::from(*level)));
                output.push(' ');
                output.push_str(text);
            }
            Block::Paragraph(text) => output.push_str(text),
            Block::List(items) => list(&mut output, items),
            Block::Table(rows) => {
                let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
                table(
                    &mut output,
                    rows.iter().map(|row| row.iter().map(String::as_str)),
                    columns,
                );
            }
            Block::Image { alt } => {
                output.push_str("![");
                output.push_str(&alt.replace(['[', ']'], "").replace('\n', " "));
                output.push_str("]()");
            }
        }
    }
    output
}

/// Writes rows of cells as a Markdown table whose first row is the header. Rows
/// shorter than `columns` are padded with empty cells.
pub(crate) fn table<'a, Row>(
    output: &mut String,
    rows: impl IntoIterator<Item = Row>,
    columns: usize,
) where
    Row: IntoIterator<Item = &'a str>,
{
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        output.push('|');
        let mut cells = row.into_iter();
        for _ in 0..columns {
            output.push(' ');
            let cell = cells.next().unwrap_or("");
            if memchr::memchr2(b'|', b'\n', cell.as_bytes()).is_some() {
                for character in cell.chars() {
                    match character {
                        '|' => output.push_str("\\|"),
                        '\n' => output.push(' '),
                        _ => output.push(character),
                    }
                }
            } else {
                output.push_str(cell);
            }
            output.push_str(" |");
        }
        if index == 0 {
            output.push_str("\n|");
            output.push_str(&" --- |".repeat(columns));
        }
    }
}

/// Writes list items, indenting each nested item under its parent's text so
/// that Markdown keeps the nesting. An item nests at most one level deeper
/// than the item before it.
fn list(output: &mut String, items: &[ListItem]) {
    struct Level {
        indent: usize,
        ordered: bool,
        number: usize,
        content: usize,
    }
    let mut levels: Vec<Level> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        let depth = usize::from(item.depth).min(levels.len());
        let continues = levels
            .get(depth)
            .is_some_and(|level| level.ordered == item.ordered);
        levels.truncate(depth + usize::from(continues));
        if continues && let Some(level) = levels.last_mut() {
            level.number += 1;
        } else {
            let indent = levels.last().map_or(0, |parent| parent.content);
            levels.push(Level {
                indent,
                ordered: item.ordered,
                number: 1,
                content: indent,
            });
        }
        let Some(level) = levels.last_mut() else {
            continue;
        };
        let marker = if level.ordered {
            format!("{}.", level.number)
        } else {
            "-".to_owned()
        };
        level.content = level.indent + marker.len() + 1;
        output.extend(std::iter::repeat_n(' ', level.indent));
        output.push_str(&marker);
        output.push(' ');
        for (line_index, line) in item.text.lines().enumerate() {
            if line_index > 0 {
                output.push('\n');
                output.extend(std::iter::repeat_n(' ', level.content));
            }
            output.push_str(line.trim());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::markdown;
    use crate::model::{Block, ListItem};

    #[test]
    fn nests_list_items_under_their_parents_text() {
        let item = |depth, ordered, text: &str| ListItem {
            depth,
            ordered,
            text: text.into(),
        };
        let mut items = vec![item(0, true, "Prepare\nthe site")];
        items.extend((0..9).map(|_| item(0, true, "Step")));
        items.extend([
            item(3, false, "Too deep"),
            item(1, true, "Numbered child"),
            item(0, false, "Bullet"),
        ]);
        let rendered = markdown(&[Block::List(items)]);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines[..3], ["1. Prepare", "   the site", "2. Step"]);
        assert_eq!(
            lines[10..],
            [
                "10. Step",
                "    - Too deep",
                "    1. Numbered child",
                "- Bullet"
            ]
        );
    }
}
