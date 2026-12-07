use super::lines::Line;

/// The Markdown heading level for a line, from 1 to 6, if it is a heading.
pub(super) fn level(_line: &Line) -> Option<u8> {
    None
}
