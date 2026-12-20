use std::io::{Cursor, Write};

use stophy_parser::{Format, ParseError, ParseOptions, parse};
use zip::write::SimpleFileOptions;

type File<'a> = (&'a str, &'a [u8]);

fn markdown(bytes: &[u8]) -> Vec<String> {
    let document = parse(bytes, ParseOptions::default()).expect("document should convert");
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
fn bracket_heavy_lines_list_links_in_linear_time_and_stack() {
    let escaped_images = (0..40).fold("x".to_owned(), |inner, _| format!("\\![{inner}](b)"));
    let cases = [
        (format!("# T\n\n{}", "[".repeat(200_000)), 0),
        (format!("# T\n\n{}", "[a](".repeat(50_000)), 0),
        (
            format!("# T\n\n{}x{}", "[".repeat(100_000), "](u)".repeat(100_000)),
            1,
        ),
        (format!("# T\n\n[{escaped_images}](u)"), 1),
    ];
    for (input, links) in cases {
        let document = parse(input.as_bytes(), ParseOptions::default()).expect("converts");
        assert_eq!(document.links.len(), links);
    }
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

#[test]
fn archives_refuse_a_file_past_a_safety_limit_instead_of_leaving_it_out() {
    let deep = format!("{{\\rtf1 {}", "{".repeat(5000));
    let files: [(&str, &[u8]); 2] = [
        ("notes/readme.md", b"# Read me\n\nHello."),
        ("deep.rtf", deep.as_bytes()),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    let zipped = zip.finish().unwrap().into_inner();
    for bytes in [zipped, tar(&files)] {
        assert_eq!(
            parse(&bytes, ParseOptions::default()),
            Err(ParseError::TooLarge)
        );
    }
}

fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = Vec::new();
    for (name, data) in files {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(b"0000644");
        header[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[148..156].copy_from_slice(b"        ");
        let sum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        archive.extend_from_slice(&header);
        archive.extend_from_slice(data);
        archive.resize(archive.len().next_multiple_of(512), 0);
    }
    archive.resize(archive.len() + 1024, 0);
    archive
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn tar_archives_convert_like_zip_archives_and_gzip_files_convert_their_file() {
    let bytes = tar(&[
        ("notes/readme.md", b"# Read me\n\nHello."),
        ("blob.bin", b"\0\x01\x02"),
        ("inner.tar", &tar(&[("a.txt", b"nested")])),
        ("data.csv.gz", &gzip(b"a,b\n1,2\n3,4\n5,6\n")),
    ]);
    assert_eq!(Format::detect(&bytes), Some(Format::Tar));
    let expected = [
        "# notes/readme.md\n\n# Read me\n\nHello.",
        "# data.csv.gz\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |",
    ];
    assert_eq!(markdown(&bytes), expected);
    assert_eq!(markdown(&gzip(&bytes)), expected);
    assert_eq!(markdown(&gzip(b"User-agent: *\n")), ["User-agent: *"]);

    let cut = &bytes[..512 + 10];
    assert_eq!(Format::detect(cut), Some(Format::Tar));
    assert!(markdown(cut).is_empty());
}

#[test]
fn archives_say_when_they_left_a_file_out() {
    let zipped = |files: &[File<'_>]| {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    let readme: File<'_> = ("readme.md", b"# Read me\n\nHello.");
    let empty: File<'_> = (".keep", b"");
    let blob: File<'_> = ("blob.bin", b"\0\x01\x02");
    let nested = zipped(&[readme]);
    let inner: File<'_> = ("inner.zip", &nested);
    let broken: File<'_> = ("broken.pdf", b"%PDF-1.7\nnot really");
    let cases: [(&[File<'_>], bool); 5] = [
        (&[readme], false),
        (&[readme, empty], false),
        (&[readme, blob], true),
        (&[readme, inner], true),
        (&[readme, broken], true),
    ];
    for (files, truncated) in cases {
        for bytes in [zipped(files), tar(files)] {
            let document = parse(&bytes, ParseOptions::default()).expect("converts");
            assert_eq!(document.pages.len(), 1, "{files:?}");
            assert_eq!(document.truncated, truncated, "{files:?}");
        }
    }
}

#[test]
fn old_v7_tar_archives_are_recognized_by_their_checksum() {
    let mut bytes = tar(&[("README", b"Plain words.")]);
    bytes[257..265].fill(0);
    bytes[148..156].copy_from_slice(b"        ");
    let sum: u32 = bytes[..512].iter().map(|&byte| u32::from(byte)).sum();
    bytes[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    assert_eq!(Format::detect(&bytes), Some(Format::Tar));
    assert_eq!(markdown(&bytes), ["# README\n\nPlain words."]);
    bytes[0] = b'r';
    assert_ne!(Format::detect(&bytes), Some(Format::Tar));
}
