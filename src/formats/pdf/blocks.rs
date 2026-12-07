use super::headings;
use super::lines::Line;
use super::tables::Table;
use crate::model::Block;

/// Assembles a page's lines into headings, paragraphs, and tables.
pub(super) fn blocks(lines: &[Line], tables: &[Table]) -> Vec<Block> {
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
        let line = &lines[index];
        if let Some(level) = headings::level(line) {
            flush(&mut blocks, &mut paragraph);
            blocks.push(Block::Heading {
                level,
                text: line.text.clone(),
            });
        } else {
            if line.breaks {
                flush(&mut blocks, &mut paragraph);
            }
            paragraph.push(&line.text);
        }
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
