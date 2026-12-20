mod archive;
mod count;
mod csv;
mod docx;
mod epub;
mod feed;
mod html;

pub use html::{page_images, page_links};
mod json;
mod mhtml;
mod mime;
mod notebook;
mod odf;
mod ole;
mod ooxml;
mod pdf;
mod plain;
mod pptx;
mod properties;
mod rtf;
mod subtitles;
mod tar;
mod text;
mod warc;
mod xlsx;
mod xml;

use std::ops::RangeInclusive;

pub use count::page_count;

use crate::{Document, Page, ParseError, ParseOptions, render};

/// A document format the parser reads. With the `serialization` feature, it reads from its
/// name in lowercase, such as `"pdf"` or `"mhtml"`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Deserialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "lowercase"))]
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
    /// A web archive as crawlers save it (`.warc`, `.warc.gz`), whose successful responses
    /// convert one after another, each under its address.
    Warc,
    /// A web page saved with its resources in one file (`.mht`, `.mhtml`).
    Mhtml,
    /// A tar archive, plain or compressed (`.tar`, `.tar.gz`, `.tgz`), whose documents convert
    /// one after another.
    Tar,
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
        if tar::detect(bytes) {
            return Some(Self::Tar);
        }
        if warc::detect(bytes) {
            return Some(Self::Warc);
        }
        if mhtml::detect(bytes) {
            return Some(Self::Mhtml);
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
/// `options`, or detects it, and treats unrecognized bytes as a PDF. Detection refuses an old
/// binary Office file with [`ParseError::LegacyOffice`], and a password-encrypted Office file
/// with [`ParseError::Protected`].
pub fn parse(bytes: &[u8], mut options: ParseOptions) -> Result<Document, ParseError> {
    if options
        .pages
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ParseError::InvalidPageRange);
    }
    crate::stop::check(options.stop.as_ref())?;
    let body = crate::decode::body(bytes)?;
    let given = options.content_type.take();
    let content_type = body.content_type.or(given.as_deref());
    let chunk_chars = options.chunk_chars;
    let max_output_bytes = options.max_output_bytes;
    let mut document = read(&body.bytes, content_type, options)?;
    if let Some(max_output_bytes) = max_output_bytes {
        let bytes: usize = document
            .pages
            .iter()
            .map(|page| {
                page.markdown.len()
                    + page.html.as_ref().map_or(0, String::len)
                    + page.raw_html.as_ref().map_or(0, String::len)
            })
            .chain(
                document
                    .attributes
                    .iter()
                    .flat_map(|found| found.values.iter().map(String::len)),
            )
            .chain(document.page_references.iter().flat_map(|refs| {
                refs.links
                    .iter()
                    .map(|link| link.url.len() + link.text.len() + link.rel.len())
                    .chain(refs.images.iter().map(String::len))
            }))
            .sum();
        if bytes > max_output_bytes {
            return Err(ParseError::OutputTooLarge { max_output_bytes });
        }
    }
    (document.links, document.images) = crate::references::references(&document.pages);
    (document.outline, document.chunks) = crate::sections::sections(&document.pages, chunk_chars);
    Ok(document)
}

fn read(
    bytes: &[u8],
    content_type: Option<&str>,
    options: ParseOptions,
) -> Result<Document, ParseError> {
    if options.input_format.is_none()
        && let Some(error) = ole::error(bytes)
    {
        return Err(error);
    }
    let format = options
        .input_format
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
        Some(Format::Text) => one_page(options, render::markdown(&plain::blocks(bytes))?),
        Some(Format::Markdown) => one_page(options, plain::markdown(bytes)),
        Some(Format::Json) => one_page(options, render::markdown(&json::blocks(bytes))?),
        Some(Format::Xml) => one_page(options, render::markdown(&xml::blocks(bytes))?),
        Some(Format::Subtitles) => one_page(options, render::markdown(&subtitles::blocks(bytes))?),
        Some(Format::Notebook) => one_page(options, notebook::markdown(bytes)?),
        Some(Format::Zip) => archive::extract(bytes, options),
        Some(Format::Warc) => warc::extract(bytes, options),
        Some(Format::Mhtml) => mhtml::extract(bytes, options),
        Some(Format::Tar) => tar::extract(bytes, options),
        Some(Format::Pdf) | None => pdf::extract(bytes, options),
    }?;
    if let Some(
        Format::Docx | Format::Xlsx | Format::Pptx | Format::Odt | Format::Ods | Format::Odp,
    ) = format
    {
        document.metadata = properties::package(bytes);
    }
    Ok(document)
}

fn one_page(options: ParseOptions, markdown: String) -> Result<Document, ParseError> {
    wanted(options.pages, 1)?;
    Ok(Document::new(1, vec![Page::new(1, markdown)]))
}

fn wanted(
    pages: Option<RangeInclusive<usize>>,
    total: usize,
) -> Result<RangeInclusive<usize>, ParseError> {
    match pages {
        Some(range) if *range.start() > total => Err(ParseError::PageOutOfRange {
            page: *range.start(),
            total_pages: total,
        }),
        Some(range) => Ok(*range.start()..=(*range.end()).min(total)),
        None => Ok(1..=total),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_past_the_last_page_stops_there() {
        assert_eq!(wanted(Some(2..=9), 3), Ok(2..=3));
        assert_eq!(wanted(None, 3), Ok(1..=3));
        assert_eq!(
            wanted(Some(4..=9), 3),
            Err(ParseError::PageOutOfRange {
                page: 4,
                total_pages: 3
            })
        );
    }

    #[test]
    fn readers_stop_between_pages_rows_and_files() {
        let stop = crate::Stop::new();
        stop.stop();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("a.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, b"hello").unwrap();
        let zip = zip.finish().unwrap().into_inner();
        let odt = concat!(
            r#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
            r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" "#,
            r#"office:mimetype="application/vnd.oasis.opendocument.text">"#,
            "<office:body><office:text><text:p>hi</text:p></office:text></office:body>",
            "</office:document>"
        );
        let documents: [&[u8]; 5] = [
            include_bytes!("../../tests/fixtures/sample.pdf"),
            b"a,b\n1,2\n3,4\n",
            odt.as_bytes(),
            &zip,
            b"<rss><channel><item><link>https://example.com/</link></item></channel></rss>",
        ];
        for bytes in documents {
            let options = ParseOptions {
                stop: Some(stop.clone()),
                ..ParseOptions::default()
            };
            assert_eq!(read(bytes, None, options), Err(ParseError::Stopped));
        }
    }
}
