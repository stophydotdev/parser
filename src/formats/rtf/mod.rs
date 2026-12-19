pub(super) mod fields;
mod lexer;
pub(super) mod pages;
pub(super) mod parser;
mod table;
mod text;

use crate::{Document, Page, ParseError, ParseOptions, render};

/// The document from its `{\rtf` header on, after an optional byte order mark and whitespace.
fn header(bytes: &[u8]) -> Option<&[u8]> {
    let body = bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(bytes)
        .trim_ascii_start();
    body.starts_with(b"{\\rtf").then_some(body)
}

/// Whether `bytes` are a Rich Text Format document.
pub(super) fn detect(bytes: &[u8]) -> bool {
    header(bytes).is_some()
}

pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let ParseOptions { pages: range, .. } = options;
    let pages = parser::parse(header(bytes).ok_or(ParseError::InvalidRtf)?)?;
    let total_pages = pages.len();
    let range = super::wanted(range, total_pages)?;
    let pages = pages
        .into_iter()
        .zip(1..)
        .filter(|(_, number)| range.contains(number))
        .map(|(blocks, number)| Ok(Page::new(number, render::markdown(&blocks)?)))
        .collect::<Result<_, ParseError>>()?;
    Ok(Document::new(total_pages, pages))
}
