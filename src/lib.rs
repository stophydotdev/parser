//! Documents into page-cited Markdown for AI tools.
//!
//! [`parse`] reads PDF, web pages and raw HTTP responses, Word, PowerPoint, Excel,
//! OpenDocument, RTF, CSV, feeds and sitemaps, EPUB, text, Markdown, JSON, XML, subtitles,
//! Jupyter notebooks, and ZIP, tar and gzip archives and web archives of them. The format comes
//! from the bytes. Every page comes back with the number a reader sees, alongside the document's
//! metadata, links, images and outline.
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let bytes = std::fs::read("report.pdf")?;
//! let document = stophy_parser::parse(&bytes, stophy_parser::ParseOptions::default())?;
//! for page in &document.pages {
//!     println!("page {}\n{}", page.number, page.markdown);
//! }
//! # Ok(())
//! # }
//! ```

mod decode;
mod formats;
mod model;
mod options;
mod output;
mod references;
mod render;
mod sections;
mod split;
mod stop;

pub use decode::{DecodeError, Decoded, decode};
pub use formats::{Format, page_count, page_images, page_links, parse};
pub use options::{AttributeQuery, Images, OutputFormat, ParseOptions};
pub use output::{Attributes, Chunk, Entry, Heading, Image, Link, MetaTag, Metadata, Ocr, Render};
pub use stop::Stop;

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct Page {
    pub number: usize,
    pub markdown: String,
    /// The web page as cleaned HTML, when [`OutputFormat::Html`] asks for it.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub html: Option<String>,
    /// The web page's HTML as it was sent, when [`OutputFormat::RawHtml`] asks for it.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub raw_html: Option<String>,
    /// Whether the page needs OCR to be read, as a scanned PDF page does.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Ocr::is_not_needed")
    )]
    pub ocr: Ocr,
    /// Whether a web page needs a browser to show its content.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Render::is_not_needed")
    )]
    pub render: Render,
}

impl Page {
    pub(crate) fn new(number: usize, markdown: String) -> Self {
        Self {
            number,
            markdown,
            html: None,
            raw_html: None,
            ocr: Ocr::NotNeeded,
            render: Render::NotNeeded,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct Document {
    pub total_pages: usize,
    pub pages: Vec<Page>,
    pub metadata: Metadata,
    /// Links in the converted content, each address once.
    pub links: Vec<Link>,
    /// Images with an address in the converted content, each address once.
    pub images: Vec<Image>,
    /// Every heading of the Markdown with its page.
    pub outline: Vec<Heading>,
    /// The Markdown in pieces, when [`ParseOptions::chunk_chars`] asks for them.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub chunks: Vec<Chunk>,
    /// Values read for [`ParseOptions::attributes`], one entry per query, in its order.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub attributes: Vec<Attributes>,
    /// Whether a limit left out part of the document, so the pages hold less than it says.
    /// Pages outside [`ParseOptions::pages`] do not count.
    pub truncated: bool,
    /// The items of a feed, or the addresses of a sitemap or sitemap index, up to 50,000.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub entries: Vec<Entry>,
}

impl Document {
    pub(crate) fn new(total_pages: usize, pages: Vec<Page>) -> Self {
        Self {
            total_pages,
            pages,
            metadata: Metadata::default(),
            links: Vec::new(),
            images: Vec::new(),
            outline: Vec::new(),
            chunks: Vec::new(),
            attributes: Vec::new(),
            truncated: false,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseError {
    #[error("page range must be nonempty and start at one or later")]
    InvalidPageRange,
    #[error("page {page} is outside a document with {total_pages} pages")]
    PageOutOfRange { page: usize, total_pages: usize },
    #[error("PDF is unreadable")]
    InvalidPdf,
    #[error("document requires a password or restricts text extraction")]
    Protected,
    #[error(
        "old binary Office file (.doc, .xls, .ppt) is not supported; save it as .docx, .xlsx or .pptx"
    )]
    LegacyOffice,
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
    #[error("output would exceed {max_output_bytes} bytes")]
    OutputTooLarge { max_output_bytes: usize },
    /// [`ParseOptions::stop`] was set before the parse finished.
    #[error("parse was stopped")]
    Stopped,
}
