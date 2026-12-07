mod fields;
mod lexer;
mod pages;
mod parser;
mod table;
mod text;

use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Where the `{\rtf` header starts, after an optional byte order mark and whitespace.
fn header(bytes: &[u8]) -> Option<usize> {
    let bom = if bytes.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    let start = bom
        + bytes[bom..]
            .iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
    bytes[start..].starts_with(b"{\\rtf").then_some(start)
}

/// Whether `bytes` are a Rich Text Format document.
pub(super) fn detect(bytes: &[u8]) -> bool {
    header(bytes).is_some()
}

pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
) -> Result<ExtractedDocument, ExtractError> {
    let ExtractOptions { pages: range, .. } = options;
    if range
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    let start = header(bytes).ok_or(ExtractError::InvalidRtf)?;
    let pages = parser::parse(&bytes[start..])?;
    let total_pages = pages.len();
    if let Some(range) = &range
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }
    let range = range.unwrap_or(1..=total_pages);
    let pages = pages
        .into_iter()
        .zip(1..)
        .filter(|(_, number)| range.contains(number))
        .map(|(blocks, number)| ExtractedPage {
            number,
            markdown: render::markdown(&blocks),
        })
        .collect();
    Ok(ExtractedDocument { total_pages, pages })
}
