#[cfg(feature = "html")]
mod decode;
mod error;
mod formats;
mod model;
mod render;

pub use error::Error;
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

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct ExtractedDocument {
    pub total_pages: usize,
    pub pages: Vec<ExtractedPage>,
}
