use stophy_parser::{Format, ParseError, ParseOptions, Stop, parse};

#[test]
fn a_stopped_parse_returns_stopped_whatever_the_format() {
    let pdf = include_bytes!("fixtures/sample.pdf");
    let documents: [(&[u8], Option<Format>); 4] = [
        (pdf, None),
        (b"a,b\n1,2\n", Some(Format::Csv)),
        (b"<!doctype html><p>Hello there.</p>", None),
        (b"Plain text.", None),
    ];
    let stop = Stop::new();
    let options = |input_format| ParseOptions {
        input_format,
        stop: Some(stop.clone()),
        ..ParseOptions::default()
    };
    for (bytes, format) in documents {
        assert!(parse(bytes, options(format)).is_ok());
    }
    stop.stop();
    for (bytes, format) in documents {
        assert_eq!(parse(bytes, options(format)), Err(ParseError::Stopped));
    }
}
