/// A unit of page content, independent of the source format.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    /// Rows of cells. The first row is the header.
    Table(Vec<Vec<String>>),
}
