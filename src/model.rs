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
    /// An image, described by its alternative text.
    Image {
        alt: String,
    },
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
