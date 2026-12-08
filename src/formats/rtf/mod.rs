mod fields;
mod lexer;
mod pages;
mod parser;
mod table;
mod text;

use super::{Format, title};
use crate::{Document, Error, Options, Page, render};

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

pub(super) fn parse(bytes: &[u8], options: &Options) -> Result<Document, Error> {
    let range = &options.pages;
    let start = header(bytes).ok_or(Error::InvalidRtf)?;
    let (pages, info_title) = parser::parse(&bytes[start..])?;
    let total_pages = pages.len();
    if let Some(range) = &range
        && *range.end() > total_pages
    {
        return Err(Error::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }
    let range = range.clone().unwrap_or(1..=total_pages);
    let pages = pages
        .into_iter()
        .zip(1..)
        .filter(|(_, number)| range.contains(number))
        .map(|(blocks, number)| Page::new(number, render::markdown(&blocks)))
        .collect();
    Ok(Document {
        title: title::clean(&info_title),
        ..Document::new(Format::Rtf, total_pages, pages)
    })
}
