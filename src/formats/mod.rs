mod pdf;
mod xlsx;

use crate::{ExtractError, ExtractOptions, ExtractedDocument};

/// A document format the parser reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Format {
    Pdf,
    Xlsx,
}

impl Format {
    /// Identifies a format from the document's own bytes.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if xlsx::detect(bytes) {
            return Some(Self::Xlsx);
        }
        let head = &bytes[..bytes.len().min(1024)];
        head.windows(5)
            .any(|window| window == b"%PDF-")
            .then_some(Self::Pdf)
    }
}

/// Converts a document to Markdown, one page at a time.
pub fn extract(bytes: &[u8], options: ExtractOptions) -> Result<ExtractedDocument, ExtractError> {
    match Format::detect(bytes) {
        Some(Format::Xlsx) => xlsx::extract(bytes, options),
        Some(Format::Pdf) | None => pdf::extract(bytes, options),
    }
}
