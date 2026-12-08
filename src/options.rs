use std::ops::RangeInclusive;

use crate::Format;

/// How [`parse`](crate::parse) reads a document. Start from [`Options::new`] and chain
/// only the settings that differ from the defaults:
///
/// ```
/// use parser::{Format, Options};
///
/// let options = Options::new().pages(2..=4).format(Format::Csv);
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Options {
    pub(crate) pages: Option<RangeInclusive<usize>>,
    pub(crate) format: Option<Format>,
    pub(crate) output: Output,
    pub(crate) base_url: Option<String>,
    pub(crate) main_content: bool,
    pub(crate) include: Vec<String>,
    pub(crate) exclude: Vec<String>,
    pub(crate) links: bool,
}

/// What each page's [`content`](crate::Page::content) is written as.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
#[non_exhaustive]
pub enum Output {
    /// GitHub-flavored Markdown, with merged table cells as HTML tables.
    #[default]
    Markdown,
    /// HTML. Not supported yet: [`parse`](crate::parse) returns
    /// [`Error::Unsupported`](crate::Error::Unsupported).
    Html,
    /// Plain text. Not supported yet: [`parse`](crate::parse) returns
    /// [`Error::Unsupported`](crate::Error::Unsupported).
    Text,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            pages: None,
            format: None,
            output: Output::Markdown,
            base_url: None,
            main_content: true,
            include: Vec::new(),
            exclude: Vec::new(),
            links: false,
        }
    }
}

impl Options {
    /// Every page, the format detected from the bytes, Markdown, only the main content of
    /// a web page, and no links.
    pub fn new() -> Self {
        Self::default()
    }

    /// Converts only the pages in `range`, numbered from 1 as a reader sees them.
    /// [`Document::total_pages`](crate::Document::total_pages) still counts every page.
    #[must_use]
    pub fn pages(mut self, range: RangeInclusive<usize>) -> Self {
        self.pages = Some(range);
        self
    }

    /// Reads the bytes as this format instead of detecting it. CSV and TSV have no magic
    /// bytes, so callers that know the format should say so.
    #[must_use]
    pub fn format(mut self, format: Format) -> Self {
        self.format = Some(format);
        self
    }

    /// Writes each page as `output` instead of Markdown.
    #[must_use]
    pub fn output(mut self, output: Output) -> Self {
        self.output = output;
        self
    }

    /// The web page's address, used to resolve relative links and images.
    #[must_use]
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    /// Converts only a web page's main content, leaving out navigation, sidebars and
    /// footers. On by default; turn it off to convert the whole page.
    #[must_use]
    pub fn main_content(mut self, main_content: bool) -> Self {
        self.main_content = main_content;
        self
    }

    /// Keeps only the parts of a web page that match these CSS selectors. Not supported
    /// yet: a nonempty list makes [`parse`](crate::parse) return
    /// [`Error::Unsupported`](crate::Error::Unsupported).
    #[must_use]
    pub fn include<S: Into<String>>(mut self, selectors: impl IntoIterator<Item = S>) -> Self {
        self.include = selectors.into_iter().map(Into::into).collect();
        self
    }

    /// Leaves out the parts of a web page that match these CSS selectors. Not supported
    /// yet: a nonempty list makes [`parse`](crate::parse) return
    /// [`Error::Unsupported`](crate::Error::Unsupported).
    #[must_use]
    pub fn exclude<S: Into<String>>(mut self, selectors: impl IntoIterator<Item = S>) -> Self {
        self.exclude = selectors.into_iter().map(Into::into).collect();
        self
    }

    /// Collects the absolute URLs the document links to in
    /// [`Document::links`](crate::Document::links).
    #[must_use]
    pub fn links(mut self, links: bool) -> Self {
        self.links = links;
        self
    }
}
