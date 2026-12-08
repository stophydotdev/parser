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
    /// The title the document declares in its metadata, such as a PDF's `/Title`, an
    /// Office document's properties, or a web page's `<title>` or else its `og:title`.
    /// Never taken from the body text.
    pub title: Option<String>,
    /// Pages in the whole document, including pages left out of a range.
    pub total_pages: usize,
    /// The converted pages, in order.
    pub pages: Vec<Page>,
    /// The absolute URLs the document links to, each once, in document order. Filled only
    /// when [`Options::links`](crate::Options::links) asks for it, and for now only for
    /// web pages, from every link on the page.
    pub links: Vec<String>,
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
    /// The page has no text, but images cover a large share of it, as on a scanned
    /// page; only OCR can read it. Only PDF pages set this.
    pub needs_ocr: bool,
}

impl Document {
    /// A Markdown document with no title or links.
    pub(crate) fn new(format: Format, total_pages: usize, pages: Vec<Page>) -> Self {
        Self {
            format,
            output: Output::Markdown,
            title: None,
            total_pages,
            pages,
            links: Vec::new(),
        }
    }
}

impl Page {
    pub(crate) fn new(number: usize, content: String) -> Self {
        Self {
            number,
            content,
            needs_ocr: false,
        }
    }
}
