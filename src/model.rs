/// A unit of page content, independent of the source format.
///
/// Text holds inline Markdown; [`crate::render::Inline`] builds it from styled runs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    /// List items in order. Nesting follows each item's depth.
    List(Vec<ListItem>),
    /// Rows of cells. The first row is the header.
    Table(Vec<Vec<String>>),
    /// Rows of cells that may span rows and columns. A cell that spans rows appears
    /// only in its first row.
    Grid(Vec<Vec<Cell>>),
    /// An image, described by its alternative text.
    Image {
        alt: String,
    },
    /// Preformatted text, such as source code, kept verbatim.
    Code {
        language: Option<String>,
        text: String,
    },
    /// Blocks quoted from another source.
    Quote(Vec<Block>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListItem {
    /// Nesting depth, from 0 for top-level items.
    pub depth: u8,
    pub ordered: bool,
    /// The marker the source shows, such as `4.` or `(b)`, in place of automatic numbering.
    pub label: Option<String>,
    pub text: String,
}

/// A table cell that may span several columns or rows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Cell {
    pub text: String,
    pub colspan: usize,
    pub rowspan: usize,
}
