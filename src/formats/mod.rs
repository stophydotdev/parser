mod csv;
mod docx;
mod feed;
#[cfg(feature = "html")]
mod html;
mod odf;
mod ooxml;
mod pdf;
mod pptx;
mod rtf;
mod text;
mod xlsx;

use std::ops::RangeInclusive;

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
    /// Delimited text. The delimiter is found from the content.
    Csv,
    /// Tab-separated text.
    Tsv,
    /// An RSS, Atom, or sitemap XML document.
    Feed,
    /// A Rich Text Format document.
    Rtf,
    /// An OpenDocument text document or template, packaged or flat (`.odt`, `.ott`, `.fodt`).
    Odt,
    /// An OpenDocument spreadsheet or template, packaged or flat (`.ods`, `.ots`, `.fods`).
    Ods,
    /// An OpenDocument presentation or template, packaged or flat (`.odp`, `.otp`, `.fodp`).
    Odp,
    /// A web page, which converts to one page of Markdown.
    #[cfg(feature = "html")]
    Html,
}

impl Format {
    /// Identifies a format from the document's own bytes. Delimited text is
    /// recognized only when it is clearly a table; pass a format hint for anything
    /// less obvious.
    ///
    /// With the `html` feature, raw HTTP responses and compressed bodies are decoded
    /// first, and a `text/html` response is a web page even without an `<html>` tag.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        #[cfg(feature = "html")]
        {
            let body = crate::decode::body(bytes).ok()?;
            Self::sniff(&body.bytes, body.content_type)
        }
        #[cfg(not(feature = "html"))]
        Self::sniff(bytes, None)
    }

    #[cfg_attr(
        not(feature = "html"),
        expect(unused_variables, reason = "only web pages carry a content type")
    )]
    fn sniff(bytes: &[u8], content_type: Option<&str>) -> Option<Self> {
        if pptx::is_presentation(bytes) {
            return Some(Self::Pptx);
        }
        if xlsx::detect(bytes) {
            return Some(Self::Xlsx);
        }
        if bytes.starts_with(b"PK\x03\x04") && docx::detect(bytes) {
            return Some(Self::Docx);
        }
        if let Some(format) = odf::detect(bytes) {
            return Some(format);
        }
        if rtf::detect(bytes) {
            return Some(Self::Rtf);
        }
        let head = &bytes[..bytes.len().min(1024)];
        if head.windows(5).any(|window| window == b"%PDF-") {
            return Some(Self::Pdf);
        }
        if feed::detect(bytes) {
            return Some(Self::Feed);
        }
        #[cfg(feature = "html")]
        if html::detect(bytes, content_type) {
            return Some(Self::Html);
        }
        csv::sniff(bytes)
    }
}

/// Converts a document to Markdown, one page at a time. Reads the format named in
/// `options`, or detects it, and treats unrecognized bytes as a PDF.
pub fn extract(bytes: &[u8], options: ExtractOptions) -> Result<ExtractedDocument, ExtractError> {
    if options
        .pages
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    #[cfg(feature = "html")]
    let body = crate::decode::body(bytes)?;
    #[cfg(feature = "html")]
    let (bytes, content_type) = (body.bytes.as_ref(), body.content_type);
    #[cfg(not(feature = "html"))]
    let content_type = None;
    match options
        .format
        .or_else(|| Format::sniff(bytes, content_type))
    {
        #[cfg(feature = "html")]
        Some(Format::Html) => html::extract(bytes, content_type, options),
        Some(Format::Pptx) => pptx::extract(bytes, options),
        Some(Format::Xlsx) => xlsx::extract(bytes, options),
        Some(Format::Docx) => docx::extract(bytes, options),
        Some(format @ (Format::Csv | Format::Tsv)) => csv::extract(bytes, options, format),
        Some(Format::Feed) => feed::extract(bytes, options),
        Some(Format::Rtf) => rtf::extract(bytes, options),
        Some(format @ (Format::Odt | Format::Ods | Format::Odp)) => {
            odf::extract(bytes, format, options)
        }
        Some(Format::Pdf) | None => pdf::extract(bytes, options),
    }
}

/// The pages to convert out of `total`: the requested range, or every page.
fn wanted(
    pages: Option<RangeInclusive<usize>>,
    total: usize,
) -> Result<RangeInclusive<usize>, ExtractError> {
    match pages {
        Some(range) if *range.end() > total => Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages: total,
        }),
        range => Ok(range.unwrap_or(1..=total)),
    }
}
