#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    List(Vec<ListItem>),
    Table(Vec<Vec<String>>),
    Grid(Vec<Vec<Cell>>),
    Image {
        alt: String,
    },
    Code {
        language: Option<String>,
        text: String,
    },
    Quote(Vec<Block>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListItem {
    pub depth: u8,
    pub ordered: bool,
    pub label: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Cell {
    pub text: String,
    pub colspan: usize,
    pub rowspan: usize,
}
