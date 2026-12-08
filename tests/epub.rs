use std::io::{Cursor, Write};

use stophy_parser::{ExtractError, ExtractOptions, extract};
use zip::write::SimpleFileOptions;

fn epub(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in std::iter::once(&("mimetype", "application/epub+zip")).chain(files) {
        zip.start_file(*name, stored).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const CONTAINER: (&str, &str) = (
    "META-INF/container.xml",
    r#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#,
);

const PACKAGE: (&str, &str) = (
    "OEBPS/book.opf",
    r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata>
<dc:title>A Short Book</dc:title><dc:creator>Ana Diaz</dc:creator><dc:language>en</dc:language>
<dc:date>1999-03-01</dc:date></metadata>
<manifest><item id="one" href="text/one.xhtml"/><item id="notes" href="text/notes.xhtml"/>
<item id="two" href="text/two%20b.xhtml"/></manifest>
<spine><itemref idref="one"/><itemref idref="notes" linear="no"/><itemref idref="two"/></spine></package>"#,
);

fn book() -> Vec<u8> {
    epub(&[
        CONTAINER,
        PACKAGE,
        (
            "OEBPS/text/one.xhtml",
            "<html><head><title>x</title><style>p{}</style></head><body><h1>One</h1><p>It <em>began</em> <a href='two%20b.xhtml'>here</a>.</p></body></html>",
        ),
        (
            "OEBPS/text/notes.xhtml",
            "<html><body><p>Notes</p></body></html>",
        ),
        (
            "OEBPS/text/two b.xhtml",
            "<html><body><h2>Two</h2><p>The end.</p></body></html>",
        ),
    ])
}

#[test]
fn reads_the_spine_in_order_with_its_metadata() {
    let document = extract(&book(), ExtractOptions::default()).unwrap();
    assert_eq!(document.total_pages, 2);
    let pages: Vec<_> = document
        .pages
        .iter()
        .map(|page| page.markdown.as_str())
        .collect();
    assert_eq!(
        pages,
        [
            "# One\n\nIt *began* [here](two%20b.xhtml).",
            "## Two\n\nThe end."
        ]
    );
    assert_eq!(document.metadata.title.as_deref(), Some("A Short Book"));
    assert_eq!(document.metadata.author.as_deref(), Some("Ana Diaz"));
    assert_eq!(document.metadata.language.as_deref(), Some("en"));
    assert_eq!(document.metadata.published.as_deref(), Some("1999-03-01"));
    assert_eq!(document.links.len(), 1);
}

#[test]
fn selects_chapters_by_page() {
    let options = ExtractOptions {
        pages: Some(2..=2),
        ..ExtractOptions::default()
    };
    let document = extract(&book(), options).unwrap();
    assert_eq!(document.pages.len(), 1);
    assert_eq!(document.pages[0].number, 2);
}

#[test]
fn broken_books_fail_cleanly() {
    assert_eq!(
        extract(&epub(&[PACKAGE]), ExtractOptions::default()),
        Err(ExtractError::InvalidEpub)
    );
    let missing_chapter = epub(&[CONTAINER, PACKAGE]);
    assert_eq!(
        extract(&missing_chapter, ExtractOptions::default()),
        Err(ExtractError::InvalidEpub)
    );
    let bytes = book();
    for end in (40..bytes.len()).step_by(97) {
        let _ = extract(&bytes[..end], ExtractOptions::default());
    }
}
