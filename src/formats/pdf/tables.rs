use super::lines::Line;

/// A table that replaces `lines[first..=last]` on its page.
#[derive(Debug)]
pub(super) struct Table {
    pub first: usize,
    pub last: usize,
    pub rows: Vec<Vec<String>>,
}

/// Finds tables among a page's lines.
pub(super) fn detect(_lines: &[Line]) -> Vec<Table> {
    Vec::new()
}
