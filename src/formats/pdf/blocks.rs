use super::headings::Heading;
use super::lines::Line;
use super::tables::Table;
use crate::model::Block;

/// Assembles a page's lines into headings, paragraphs, and tables.
pub(super) fn blocks(lines: &[Line], tables: &[Table], headings: &[Heading]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if let Some(table) = tables.iter().find(|table| table.first == index) {
            flush(&mut blocks, &mut paragraph);
            blocks.push(Block::Table(table.rows.clone()));
            index = table.last + 1;
            continue;
        }
        if let Some(heading) = headings.iter().find(|heading| heading.first == index) {
            flush(&mut blocks, &mut paragraph);
            let text = lines[heading.first..=heading.last]
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            blocks.push(Block::Heading {
                level: heading.level,
                text,
            });
            index = heading.last + 1;
            continue;
        }
        let line = &lines[index];
        if line.breaks {
            flush(&mut blocks, &mut paragraph);
        }
        paragraph.push(&line.text);
        index += 1;
    }
    flush(&mut blocks, &mut paragraph);
    blocks
}

fn flush(blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(paragraph.join("\n")));
        paragraph.clear();
    }
}
