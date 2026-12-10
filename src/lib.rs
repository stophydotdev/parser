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
mod output;
mod references;
mod render;
mod sections;
mod split;

pub use formats::{Format, parse};
pub use output::{Chunk, Heading, Image, Link, MetaTag, Metadata, Ocr};

/// How to parse a document. The names follow the Stophy API's `parse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseOptions {
    pub pages: Option<std::ops::RangeInclusive<usize>>,
    /// Reads the bytes as this format instead of detecting it. CSV and TSV have no
    /// magic bytes, so callers that know the format should say so.
    pub input_format: Option<Format>,
    /// The `Content-Type` header the bytes came with, such as `text/html; charset=windows-1251`,
    /// for callers that hold a response's headers apart from its body. It marks the bytes as a
    /// web page and names their character set. A raw HTTP response's own `Content-Type` wins.
    pub content_type: Option<String>,
    /// The web page's address, used to resolve relative links and images.
    pub base_url: Option<String>,
    /// What to return. Markdown, links and images always come back, so naming them changes
    /// nothing; [`OutputFormat::Html`] and [`OutputFormat::RawHtml`] add to each web page.
    pub formats: Vec<OutputFormat>,
    /// Converts only a web page's main content, without menus, headers, footers and ads.
    /// `true` by default.
    pub only_main_content: bool,
    /// CSS selectors for the parts of a web page to convert, such as `article` or
    /// `#content > .post`. When any is set, they replace main-content detection.
    ///
    /// Selectors take element names, `*`, `#id` and `.class`, joined by descendant
    /// (space) and child (`>`) combinators, and separated by commas.
    pub include_tags: Vec<String>,
    /// CSS selectors for parts of a web page to leave out, such as `.sidebar` or `nav`, in
    /// the same syntax as [`ParseOptions::include_tags`].
    pub exclude_tags: Vec<String>,
    /// Also splits the Markdown into [`Document::chunks`] of at most this many
    /// characters, starting a new chunk at every heading.
    pub chunk_chars: Option<usize>,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            pages: None,
            input_format: None,
            content_type: None,
            base_url: None,
            formats: Vec::new(),
            only_main_content: true,
            include_tags: Vec::new(),
            exclude_tags: Vec::new(),
            chunk_chars: None,
        }
    }
}

/// A result to return, by the name the Stophy API gives it. With the
/// `serialization` feature, it reads from that name: `"markdown"`, `"html"`, `"rawHtml"`,
/// `"links"` or `"images"`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Deserialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
#[non_exhaustive]
pub enum OutputFormat {
    /// [`Page::markdown`], always returned.
    Markdown,
    /// [`Page::html`]: each web page's converted content as cleaned HTML, semantic elements
    /// only, with links and images resolved.
    Html,
    /// [`Page::raw_html`]: each web page's HTML as it was sent, decoded to text.
    RawHtml,
    /// [`Document::links`], always returned.
    Links,
    /// [`Document::images`], always returned.
    Images,
}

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
}

impl Page {
    pub(crate) fn new(number: usize, markdown: String) -> Self {
        Self {
            number,
            markdown,
            html: None,
            raw_html: None,
            ocr: Ocr::NotNeeded,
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
}
