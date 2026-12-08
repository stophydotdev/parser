use crate::{Format, Output};

/// A converted document, one entry per page.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
#[non_exhaustive]
pub struct Document {
    /// The format the bytes were read as.
    pub format: Format,
    /// What each page's content is written as.
    pub output: Output,
    /// Pages in the whole document, including pages left out of a range.
    pub total_pages: usize,
    /// The converted pages, in order.
    pub pages: Vec<Page>,
}

/// One page of a document.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
#[non_exhaustive]
pub struct Page {
    /// The number a reader sees: the PDF page, the page after a page break, the slide or
    /// the sheet, from 1.
    pub number: usize,
    /// The page written as the document's [`output`](Document::output).
    pub content: String,
}

impl Document {
    /// A Markdown document.
    pub(crate) fn new(format: Format, total_pages: usize, pages: Vec<Page>) -> Self {
        Self {
            format,
            output: Output::Markdown,
            total_pages,
            pages,
        }
    }
}

impl Page {
    pub(crate) fn new(number: usize, content: String) -> Self {
        Self { number, content }
    }
}
