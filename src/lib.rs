//! Documents into page-cited Markdown for AI tools.
//!
//! [`extract`] reads PDF, web pages and raw HTTP responses, Word, PowerPoint, Excel,
//! OpenDocument, RTF, CSV, feeds and sitemaps, EPUB, text, Markdown, JSON, XML, subtitles,
//! Jupyter notebooks, and ZIP, tar and gzip archives and web archives of them. The format comes
//! from the bytes. Every page comes back with the number a reader sees, alongside the document's
//! metadata, links, images and outline.
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let bytes = std::fs::read("report.pdf")?;
//! let document = stophy_parser::extract(&bytes, stophy_parser::ExtractOptions::default())?;
//! for page in &document.pages {
//!     println!("page {}\n{}", page.number, page.markdown);
//! }
//! # Ok(())
//! # }
//! ```

mod decode;
mod formats;
mod model;
mod output;
mod references;
mod render;
mod sections;

pub use formats::{Format, extract};
pub use output::{Chunk, Heading, Image, Link, MetaTag, Metadata, Ocr};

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
    /// CSS selectors for the parts of a web page to convert, such as `article` or
    /// `#content > .post`. When any is set, they replace main-content detection.
    ///
    /// Selectors take element names, `*`, `#id` and `.class`, joined by descendant
    /// (space) and child (`>`) combinators, and separated by commas.
    pub include: Vec<String>,
    /// CSS selectors for parts of a web page to leave out, such as `.sidebar` or `nav`, in
    /// the same syntax as [`ExtractOptions::include`].
    pub exclude: Vec<String>,
    /// Also writes each web page's converted content as cleaned HTML in
    /// [`ExtractedPage::html`]: semantic elements only, with links and images resolved.
    pub cleaned_html: bool,
    /// Also splits the Markdown into [`ExtractedDocument::chunks`] of at most about this many
    /// characters, starting a new chunk at every heading.
    pub chunk_chars: Option<usize>,
}

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct ExtractedPage {
    pub number: usize,
    pub markdown: String,
    /// The page as cleaned HTML, when [`ExtractOptions::cleaned_html`] asks for it.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub html: Option<String>,
    /// Whether the page needs OCR to be read, as a scanned PDF page does.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Ocr::is_not_needed")
    )]
    pub ocr: Ocr,
}

impl ExtractedPage {
    pub(crate) fn new(number: usize, markdown: String) -> Self {
        Self {
            number,
            markdown,
            html: None,
            ocr: Ocr::NotNeeded,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct ExtractedDocument {
    pub total_pages: usize,
    pub pages: Vec<ExtractedPage>,
    pub metadata: Metadata,
    /// Links in the converted content, each address once.
    pub links: Vec<Link>,
    /// Images with an address in the converted content, each address once.
    pub images: Vec<Image>,
    /// Every heading of the Markdown with its page.
    pub outline: Vec<Heading>,
    /// The Markdown in pieces, when [`ExtractOptions::chunk_chars`] asks for them.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub chunks: Vec<Chunk>,
}

impl ExtractedDocument {
    pub(crate) fn new(total_pages: usize, pages: Vec<ExtractedPage>) -> Self {
        Self {
            total_pages,
            pages,
            metadata: Metadata::default(),
            links: Vec::new(),
            images: Vec::new(),
            outline: Vec::new(),
            chunks: Vec::new(),
        }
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
    #[error("EPUB book is unreadable")]
    InvalidEpub,
    #[error("Jupyter notebook is unreadable")]
    InvalidNotebook,
    #[error("ZIP archive is unreadable")]
    InvalidArchive,
    #[error("web archive is unreadable")]
    InvalidWarc,
    #[error("saved web page is unreadable")]
    InvalidMhtml,
    #[error("tar archive is unreadable")]
    InvalidTar,
    #[error("selector `{selector}` is not supported")]
    InvalidSelector { selector: String },
}
