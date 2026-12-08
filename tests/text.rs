use std::io::{Cursor, Write};

use parser::{ExtractOptions, Format, extract};
use zip::write::SimpleFileOptions;

fn markdown(bytes: &[u8]) -> Vec<String> {
    let document = extract(bytes, ExtractOptions::default()).expect("document should convert");
    document
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

#[test]
fn text_formats_are_told_apart() {
    let cases: [(&[u8], Format); 8] = [
        (b"User-agent: *\nDisallow: /", Format::Text),
        (b"# Title\n\nBody.", Format::Markdown),
        (b"{\"a\": 1}", Format::Json),
        (b"{\"nbformat\": 4, \"cells\": []}", Format::Notebook),
        (b"<?xml version=\"1.0\"?><data><v>1</v></data>", Format::Xml),
        (b"WEBVTT\n\n00:01.000 --> 00:02.000\nHi", Format::Subtitles),
        (b"a,b\n1,2\n3,4\n5,6\n", Format::Csv),
        (
            b"<rss version=\"2.0\"><channel><title>T</title></channel></rss>",
            Format::Feed,
        ),
    ];
    for (bytes, format) in cases {
        assert_eq!(
            Format::detect(bytes),
            Some(format),
            "{}",
            String::from_utf8_lossy(bytes)
        );
    }
    assert_eq!(Format::detect(b"\x00\x01\x02binary"), None);
}

#[test]
fn text_formats_convert() {
    assert_eq!(
        markdown(b"Line one\nline two\n\nNext"),
        ["Line one\nline two\n\nNext"]
    );
    assert_eq!(
        markdown(b"# Title\r\n\r\nBody *as written*.\r\n"),
        ["# Title\n\nBody *as written*."]
    );
    assert_eq!(markdown(b"[1,2]"), ["```json\n[\n  1,\n  2\n]\n```"]);
    assert_eq!(markdown(b"<a><b>x</b></a>"), ["b: x"]);
}

#[test]
fn archives_convert_each_document_in_order() {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in [
        ("notes/readme.md", "# Read me\n\nHello."),
        ("data.csv", "a,b\n1,2\n3,4\n5,6\n"),
        ("blob.bin", "\u{0}\u{1}\u{2}"),
        ("inner.zip", "PK\u{3}\u{4}"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    assert_eq!(Format::detect(&bytes), Some(Format::Zip));
    assert_eq!(
        markdown(&bytes),
        [
            "# notes/readme.md\n\n# Read me\n\nHello.",
            "# data.csv\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |",
        ]
    );
}
