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
mod title;
mod xlsx;

use crate::{Document, Error, Options, Output};

/// A document format the parser reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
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
/// `options`, or detects it from the bytes. Bytes that no format recognizes are tried as
/// a PDF, since some PDFs carry junk before their header, and fail with
/// [`Error::Unsupported`] when they are not one. Options the parser does not support yet
/// fail with [`Error::Unsupported`] before any reading.
pub fn parse(bytes: &[u8], options: &Options) -> Result<Document, Error> {
    #[cfg(feature = "html")]
    let body = crate::decode::body(bytes)?;
    #[cfg(feature = "html")]
    let (bytes, content_type) = (body.bytes.as_ref(), body.content_type);
    #[cfg(not(feature = "html"))]
    let content_type = None;
    if options
        .pages
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(Error::InvalidPageRange);
    }
    if options.output != Output::Markdown
        || !options.include.is_empty()
        || !options.exclude.is_empty()
    {
        return Err(Error::Unsupported);
    }
    match options
        .format
        .or_else(|| Format::sniff(bytes, content_type))
    {
        #[cfg(feature = "html")]
        Some(Format::Html) => html::parse(bytes, content_type, options),
        Some(Format::Pptx) => pptx::parse(bytes, options),
        Some(Format::Xlsx) => xlsx::parse(bytes, options),
        Some(Format::Docx) => docx::parse(bytes, options),
        Some(format @ (Format::Csv | Format::Tsv)) => csv::parse(bytes, options, format),
        Some(Format::Feed) => feed::parse(bytes, options),
        Some(Format::Rtf) => rtf::parse(bytes, options),
        Some(format @ (Format::Odt | Format::Ods | Format::Odp)) => {
            odf::parse(bytes, format, options)
        }
        Some(Format::Pdf) => pdf::parse(bytes, options),
        None => pdf::parse(bytes, options).map_err(|error| match error {
            Error::InvalidPdf => Error::Unsupported,
            error => error,
        }),
    }
}
