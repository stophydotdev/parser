use std::io::{Cursor, Write};
use std::ops::RangeInclusive;

use parser::{ExtractOptions, Format, extract};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Extracts `bytes` as detected, as each hint that detection would not pick, and as the
/// first hint with a page range, the whole web page and a base URL, checking the page
/// numbers of every result.
pub fn check(bytes: &[u8], hints: &[Format]) {
    let detected = Format::detect(bytes).unwrap_or(Format::Pdf);
    run(bytes, None, None);
    for &hint in hints.iter().filter(|&&hint| hint != detected) {
        run(bytes, Some(hint), None);
    }
    run(bytes, hints.first().copied(), Some(2..=3));
}

/// Checks a ZIP package. An input that starts with `=== ` lists parts instead, each a
/// `=== name` line followed by its content, and is stored as a ZIP first so mutations
/// reach the XML without breaking checksums.
pub fn check_package(data: &[u8], hints: &[Format]) {
    match data.strip_prefix(b"=== ") {
        Some(listing) => check(&package(listing), hints),
        None => check(data, hints),
    }
}

fn run(bytes: &[u8], format: Option<Format>, pages: Option<RangeInclusive<usize>>) {
    let options = ExtractOptions {
        pages: pages.clone(),
        format,
        whole_page: pages.is_some(),
        base_url: pages
            .is_some()
            .then(|| "https://example.com/a/b?c#d".to_owned()),
    };
    let Ok(document) = extract(bytes, options) else {
        return;
    };
    let mut previous = 0;
    for page in &document.pages {
        assert!(
            previous < page.number && page.number <= document.total_pages,
            "page {} after page {previous} of {}",
            page.number,
            document.total_pages
        );
        assert!(
            pages
                .as_ref()
                .is_none_or(|range| range.contains(&page.number)),
            "page {} outside {pages:?}",
            page.number
        );
        previous = page.number;
    }
}

fn package(mut listing: &[u8]) -> Vec<u8> {
    const SEPARATOR: &[u8] = b"\n=== ";
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    loop {
        let end = listing
            .windows(SEPARATOR.len())
            .position(|window| window == SEPARATOR);
        let part = &listing[..end.unwrap_or(listing.len())];
        let (name, content) = match part.iter().position(|&byte| byte == b'\n') {
            Some(newline) => (&part[..newline], &part[newline + 1..]),
            None => (part, &[][..]),
        };
        if zip
            .start_file(String::from_utf8_lossy(name), stored)
            .is_ok()
        {
            let _ = zip.write_all(content);
        }
        match end {
            Some(end) => listing = &listing[end + SEPARATOR.len()..],
            None => break,
        }
    }
    zip.finish().map(Cursor::into_inner).unwrap_or_default()
}
