use super::{Format, ole, pdf, pptx, read, xlsx};
use crate::{ParseError, ParseOptions};

/// The number of pages [`crate::parse`] reports as [`crate::Document::total_pages`], found
/// with as little work as the format allows, such as to price a job before converting it.
/// Detects the format as [`crate::parse`] does, unless `input_format` names it.
///
/// A PDF counts the pages of its page tree, a PowerPoint presentation its slides, hidden ones
/// included, and an Excel workbook its visible sheets, all without reading any page. Web pages,
/// text, Markdown, JSON, XML and subtitles are one page. Feeds, notebooks and saved web pages
/// are one page too, but are read so that an unreadable one fails as it would in `parse`. The
/// other formats have no page count of their own, so they are read to find where pages break
/// and convert only their first page: Word, OpenDocument and RTF documents split at page breaks,
/// CSV every 1,000 rows, EPUB at chapters, and archives at the pages of each file inside.
pub fn page_count(bytes: &[u8], input_format: Option<Format>) -> Result<usize, ParseError> {
    let body = crate::decode::body(bytes)?;
    if input_format.is_none()
        && let Some(error) = ole::error(&body.bytes)
    {
        return Err(error);
    }
    let format = input_format.or_else(|| Format::sniff(&body.bytes, body.content_type));
    match format {
        Some(Format::Pdf) | None => pdf::page_count(&body.bytes),
        Some(Format::Pptx) => pptx::page_count(&body.bytes),
        Some(Format::Xlsx) => xlsx::page_count(&body.bytes),
        Some(
            Format::Html
            | Format::Text
            | Format::Markdown
            | Format::Json
            | Format::Xml
            | Format::Subtitles,
        ) => Ok(1),
        Some(format) => {
            let first_page = ParseOptions {
                pages: Some(1..=1),
                input_format: Some(format),
                ..ParseOptions::default()
            };
            match read(&body.bytes, body.content_type, first_page) {
                Ok(document) => Ok(document.total_pages),
                Err(ParseError::PageOutOfRange { total_pages, .. }) => Ok(total_pages),
                Err(error) => Err(error),
            }
        }
    }
}
