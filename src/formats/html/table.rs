use super::parse::{Document, PRESENTATION};
use super::tag::Tag;

/// Readability's test for a table of data rather than layout: one with a caption or header
/// cells, or with enough rows and columns, and no table nested inside it.
pub(super) fn is_data_table(document: &Document, index: u32) -> bool {
    let node = document.nodes[index as usize];
    if node.flags & PRESENTATION != 0 {
        return false;
    }
    let mut rows = 0;
    let mut columns = 0;
    let mut cells = 0;
    let mut header = false;
    for child in &document.nodes[index as usize + 1..node.end as usize] {
        match child.tag {
            Tag::Table => return false,
            Tag::Tr => {
                rows += 1;
                cells = 0;
            }
            Tag::Td | Tag::Th => {
                cells += 1;
                columns = columns.max(cells);
                header |= child.tag == Tag::Th;
            }
            Tag::Caption | Tag::Thead | Tag::Tfoot | Tag::Colgroup | Tag::Col => header = true,
            _ => {}
        }
    }
    if header {
        return rows > 0;
    }
    if rows <= 1 || columns <= 1 {
        return false;
    }
    rows >= 10 || columns > 4 || rows * columns > 10
}
