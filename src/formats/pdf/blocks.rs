use super::headings::Heading;
use super::lines::Line;
use super::tables::Table;
use crate::model::Block;

/// Assembles a page's lines into headings, paragraphs, and tables. `tables` are in
/// the order of the lines they go before.
pub(super) fn blocks(lines: &[Line], tables: &[Table], headings: &[Heading]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut in_table = vec![false; lines.len()];
    for &line in tables.iter().flat_map(|table| &table.lines) {
        in_table[line] = true;
    }
    let mut tables = tables.iter().peekable();
    let mut index = 0;
    while index < lines.len() {
        while let Some(table) = tables.next_if(|table| table.at <= index) {
            flush(&mut blocks, &mut paragraph);
            blocks.push(Block::Grid(table.rows.clone()));
        }
        if in_table[index] {
            index += 1;
            continue;
        }
        if let Some(heading) = headings.iter().find(|heading| heading.first == index) {
            flush(&mut blocks, &mut paragraph);
            let text = (heading.first..=heading.last)
                .filter(|&line| !in_table[line])
                .map(|line| lines[line].text.as_str())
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
    blocks.extend(tables.map(|table| Block::Grid(table.rows.clone())));
    blocks
}

fn flush(blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(paragraph.join("\n")));
        paragraph.clear();
    }
}
