mod archive;
mod csv;
mod docx;
mod epub;
mod feed;
mod html;
mod json;
mod notebook;
mod odf;
mod ooxml;
mod pdf;
mod plain;
mod pptx;
mod properties;
mod rtf;
mod subtitles;
mod text;
mod xlsx;
mod xml;

use std::ops::RangeInclusive;

use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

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
    Html,
    /// An EPUB book, one page per document in its reading order.
    Epub,
    /// Plain text, such as `.txt` files and `robots.txt`.
    Text,
    /// Markdown, passed through as written.
    Markdown,
    /// JSON, as a code block.
    Json,
    /// XML that no other reader claims, as its text labelled by element.
    Xml,
    /// SubRip (`.srt`) or WebVTT (`.vtt`) subtitles, one paragraph per cue.
    Subtitles,
    /// A Jupyter notebook.
    Notebook,
    /// A ZIP archive, whose documents convert one after another.
    Zip,
}

impl Format {
    /// Identifies a format from the document's own bytes. Delimited text is
    /// recognized only when it is clearly a table; pass a format hint for anything
    /// less obvious.
    ///
    /// Raw HTTP responses and compressed bodies are decoded first, and a `text/html`
    /// response is a web page even without an `<html>` tag.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        let body = crate::decode::body(bytes).ok()?;
        Self::sniff(&body.bytes, body.content_type)
    }

    fn sniff(bytes: &[u8], content_type: Option<&str>) -> Option<Self> {
        if epub::detect(bytes) {
            return Some(Self::Epub);
        }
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
        if bytes.starts_with(b"PK\x03\x04") {
            return Some(Self::Zip);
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
        if html::detect(bytes, content_type) {
            return Some(Self::Html);
        }
        if !plain::is_text(bytes) {
            return None;
        }
        Some(if subtitles::detect(bytes) {
            Self::Subtitles
        } else if json::detect(bytes) {
            if notebook::detect(bytes) {
                Self::Notebook
            } else {
                Self::Json
            }
        } else if xml::detect(bytes) {
            Self::Xml
        } else if let Some(format) = csv::sniff(bytes) {
            format
        } else if plain::is_markdown(bytes) {
            Self::Markdown
        } else {
            Self::Text
        })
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
    let body = crate::decode::body(bytes)?;
    let (bytes, content_type) = (body.bytes.as_ref(), body.content_type);
    let chunk_chars = options.chunk_chars;
    let format = options
        .format
        .or_else(|| Format::sniff(bytes, content_type));
    let mut document = match format {
        Some(Format::Html) => html::extract(bytes, content_type, options),
        Some(Format::Epub) => epub::extract(bytes, options),
        Some(Format::Pptx) => pptx::extract(bytes, options),
        Some(Format::Xlsx) => xlsx::extract(bytes, options),
        Some(Format::Docx) => docx::extract(bytes, options),
        Some(format @ (Format::Csv | Format::Tsv)) => csv::extract(bytes, options, format),
        Some(Format::Feed) => feed::extract(bytes, options),
        Some(Format::Rtf) => rtf::extract(bytes, options),
        Some(format @ (Format::Odt | Format::Ods | Format::Odp)) => {
            odf::extract(bytes, format, options)
        }
        Some(Format::Text) => one_page(options, render::markdown(&plain::blocks(bytes))),
        Some(Format::Markdown) => one_page(options, plain::markdown(bytes)),
        Some(Format::Json) => one_page(options, render::markdown(&json::blocks(bytes))),
        Some(Format::Xml) => one_page(options, render::markdown(&xml::blocks(bytes))),
        Some(Format::Subtitles) => one_page(options, render::markdown(&subtitles::blocks(bytes))),
        Some(Format::Notebook) => one_page(options, notebook::markdown(bytes)?),
        Some(Format::Zip) => archive::extract(bytes, options),
        Some(Format::Pdf) | None => pdf::extract(bytes, options),
    }?;
    if let Some(
        Format::Docx | Format::Xlsx | Format::Pptx | Format::Odt | Format::Ods | Format::Odp,
    ) = format
    {
        document.metadata = properties::package(bytes);
    }
    (document.links, document.images) = crate::references::references(&document.pages);
    (document.outline, document.chunks) = crate::sections::sections(&document.pages, chunk_chars);
    Ok(document)
}

/// A document that is one page of Markdown.
fn one_page(options: ExtractOptions, markdown: String) -> Result<ExtractedDocument, ExtractError> {
    wanted(options.pages, 1)?;
    Ok(ExtractedDocument::new(
        1,
        vec![ExtractedPage::new(1, markdown)],
    ))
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
