use crate::model::Block;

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
            Block::Table(rows) => table(&mut output, rows),
        }
    }
    output
}

fn table(output: &mut String, rows: &[Vec<String>]) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        output.push('|');
        for column in 0..columns {
            let cell = row.get(column).map_or("", String::as_str);
            output.push(' ');
            output.push_str(&cell.replace('|', "\\|").replace('\n', " "));
            output.push_str(" |");
        }
        if index == 0 {
            output.push_str("\n|");
            output.push_str(&" --- |".repeat(columns));
        }
    }
}
