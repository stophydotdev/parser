#[cfg(feature = "html")]
mod decode;
mod formats;
mod model;
mod render;

pub use formats::{Format, extract};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtractOptions {
    pub pages: Option<std::ops::RangeInclusive<usize>>,
    /// Reads the bytes as this format instead of detecting it. CSV and TSV have no
    /// magic bytes, so callers that know the format should say so.
    pub format: Option<Format>,
    /// The web page's address, used to resolve relative links and images.
    pub base_url: Option<String>,
    /// Converts the whole web page instead of only its main content.
    pub whole_page: bool,
}

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct ExtractedPage {
    pub number: usize,
    pub markdown: String,
}

impl ExtractedPage {
    pub(crate) fn new(number: usize, markdown: String) -> Self {
        Self { number, markdown }
    }
}

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct ExtractedDocument {
    pub total_pages: usize,
    pub pages: Vec<ExtractedPage>,
}

impl ExtractedDocument {
    pub(crate) fn new(total_pages: usize, pages: Vec<ExtractedPage>) -> Self {
        Self { total_pages, pages }
    }
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtractError {
    #[error("page range must be nonempty and start at one or later")]
    InvalidPageRange,
    #[error("page {page} is outside a document with {total_pages} pages")]
    PageOutOfRange { page: usize, total_pages: usize },
    #[error("PDF is unreadable")]
    InvalidPdf,
    #[error("PDF requires a password or restricts text extraction")]
    Protected,
    #[error("could not extract page {page}")]
    PageFailed { page: usize },
    #[error("presentation is unreadable")]
    InvalidPresentation,
    #[error("workbook is unreadable")]
    InvalidWorkbook,
    #[error("feed or sitemap is unreadable")]
    InvalidFeed,
    #[error("document exceeds the size limits for safe extraction")]
    TooLarge,
    #[error("Word document is unreadable")]
    InvalidDocx,
    #[error("RTF document is unreadable")]
    InvalidRtf,
    #[error("OpenDocument file is unreadable")]
    InvalidOpenDocument,
    #[error("response body could not be decompressed")]
    Undecodable,
}
