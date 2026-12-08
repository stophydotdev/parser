/// Why a document could not be converted.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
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
