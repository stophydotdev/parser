mod docx;
mod ooxml;
mod pdf;
mod pptx;
mod xlsx;

use crate::{ExtractError, ExtractOptions, ExtractedDocument};

/// A document format the parser reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Format {
    Pdf,
    /// A PowerPoint presentation, slide show, or template.
    Pptx,
    /// An Excel workbook.
    Xlsx,
    /// A Word document, macro-enabled document, or template.
    Docx,
}

impl Format {
    /// Identifies a format from the document's own bytes.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if pptx::is_presentation(bytes) {
            return Some(Self::Pptx);
        }
        if xlsx::detect(bytes) {
            return Some(Self::Xlsx);
        }
        if bytes.starts_with(b"PK\x03\x04") && docx::detect(bytes) {
            return Some(Self::Docx);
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
        Some(Format::Pptx) => pptx::extract(bytes, options),
        Some(Format::Xlsx) => xlsx::extract(bytes, options),
        Some(Format::Docx) => docx::extract(bytes, options),
        Some(Format::Pdf) | None => pdf::extract(bytes, options),
    }
}
