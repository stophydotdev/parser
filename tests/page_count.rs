use std::io::{Cursor, Write};

use stophy_parser::{Format, ParseError, ParseOptions, page_count, parse};

fn total_pages(bytes: &[u8], input_format: Option<Format>) -> usize {
    let options = ParseOptions {
        input_format,
        ..ParseOptions::default()
    };
    parse(bytes, options).unwrap().total_pages
}

#[test]
fn counts_the_pages_parse_reports() {
    let mut csv = String::from("id,name\n");
    for row in 0..2_500 {
        csv.push_str(&format!("{row},row {row}\n"));
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in [("a.md", "# A"), ("b.csv", csv.as_str())] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let zip = zip.finish().unwrap().into_inner();
    let documents: [(&[u8], Option<Format>, usize); 6] = [
        (include_bytes!("fixtures/sample.pdf"), None, 101),
        (csv.as_bytes(), Some(Format::Csv), 3),
        (b"\n", Some(Format::Csv), 0),
        (b"<!doctype html><p>One page.</p>", None, 1),
        (
            b"<rss><channel><item><title>A</title></item></channel></rss>",
            None,
            1,
        ),
        (&zip, None, 4),
    ];
    for (bytes, format, pages) in documents {
        assert_eq!(page_count(bytes, format), Ok(pages));
        assert_eq!(total_pages(bytes, format), pages);
    }
}

#[test]
fn refuses_what_parse_refuses() {
    assert_eq!(
        page_count(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", None),
        Err(ParseError::LegacyOffice)
    );
    assert_eq!(
        page_count(b"not a document", Some(Format::Pdf)),
        Err(ParseError::InvalidPdf)
    );
}
