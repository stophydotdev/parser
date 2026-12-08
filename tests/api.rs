use std::io::ErrorKind;

use parser::{Error, Format, Options, Output, parse, parse_file};

const CSV: &[u8] = b"id;name\n1;Ada\n2;Grace\n3;Edsger\n";

#[test]
fn options_the_parser_does_not_support_yet_are_refused() {
    for options in [
        Options::new().output(Output::Html),
        Options::new().output(Output::Text),
        Options::new().include(["article"]),
        Options::new().exclude([String::from("nav")]),
    ] {
        assert_eq!(parse(CSV, &options), Err(Error::Unsupported));
    }
    let document = parse(CSV, &Options::new().include(Vec::<String>::new())).unwrap();
    assert_eq!(document.output, Output::Markdown);
}

#[test]
fn bytes_no_reader_accepts_are_unsupported() {
    assert_eq!(
        parse(b"plain words", &Options::new()),
        Err(Error::Unsupported)
    );
    assert_eq!(
        parse(CSV, &Options::new().pages(0..=1)),
        Err(Error::InvalidPageRange)
    );
}

#[test]
fn parse_file_reads_the_file_it_names() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/headings.pdf");
    let options = Options::new().pages(1..=1);
    assert_eq!(
        parse_file(path, &options),
        parse(include_bytes!("fixtures/headings.pdf"), &options)
    );
    assert_eq!(
        parse_file(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/missing.pdf"),
            &options
        ),
        Err(Error::Io(ErrorKind::NotFound))
    );
}

#[cfg(feature = "serialization")]
#[test]
fn documents_serialize_in_camel_case() {
    let document = parse(CSV, &Options::new().format(Format::Csv)).unwrap();
    assert_eq!(
        serde_json::to_value(&document).unwrap(),
        serde_json::json!({
            "format": "csv",
            "output": "markdown",
            "title": null,
            "totalPages": 1,
            "pages": [{
                "number": 1,
                "content": "| id | name |\n| --- | --- |\n| 1 | Ada |\n| 2 | Grace |\n| 3 | Edsger |",
                "needsOcr": false
            }],
            "links": []
        })
    );
}
