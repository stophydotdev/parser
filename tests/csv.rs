use stophy_parser::{Format, ParseError, ParseOptions, parse};

fn with_format(format: Format) -> ParseOptions {
    ParseOptions {
        input_format: Some(format),
        ..ParseOptions::default()
    }
}

#[test]
fn reads_csv_and_tsv_when_the_caller_names_the_format() {
    let csv = parse(b"a,b\n1,2\n", with_format(Format::Csv)).unwrap();
    assert_eq!(csv.pages[0].markdown, "| a | b |\n| --- | --- |\n| 1 | 2 |");
    let tsv = parse(b"a\tb\n1\t2\n", with_format(Format::Tsv)).unwrap();
    assert_eq!(tsv.pages[0].markdown, csv.pages[0].markdown);
}

#[test]
fn a_hint_overrides_detection() {
    let table = b"a,b,c\n1,2,3\n4,5,6\n";
    assert_eq!(Format::detect(table), Some(Format::Csv));
    assert!(parse(table, with_format(Format::Pdf)).is_err());
}

#[test]
fn sniffs_clearly_delimited_text_without_a_hint() {
    let csv = b"id;name\n1;Ada\n2;Grace\n3;Edsger\n";
    assert_eq!(Format::detect(csv), Some(Format::Csv));
    let document = parse(csv, ParseOptions::default()).unwrap();
    assert_eq!(
        document.pages[0].markdown,
        "| id | name |\n| --- | --- |\n| 1 | Ada |\n| 2 | Grace |\n| 3 | Edsger |"
    );
    assert_eq!(
        Format::detect(b"id\tname\n1\tAda\n2\tGrace\n"),
        Some(Format::Tsv)
    );
}

#[test]
fn does_not_mistake_prose_or_markup_for_a_table() {
    let prose = b"Dear all, thanks for coming, and safe travels.\nPlease send notes, slides, and photos.\nBest, the team\n";
    let html = b"<html><body><p>a, b, c</p>\n<p>d, e, f</p>\n<p>g, h, i</p></body></html>";
    let json = b"{\"a\":1,\"b\":2}\n{\"a\":3,\"b\":4}\n{\"a\":5,\"b\":6}\n";
    for bytes in [&prose[..], html, json] {
        assert!(!matches!(
            Format::detect(bytes),
            Some(Format::Csv | Format::Tsv)
        ));
    }
}

#[test]
fn a_wide_header_above_many_short_rows_is_refused_not_padded_on_every_page() {
    let mut csv = "h,".repeat(2_999) + "h\n";
    csv.push_str(&"x\n".repeat(2_000));
    assert_eq!(
        parse(csv.as_bytes(), with_format(Format::Csv)).err(),
        Some(ParseError::TooLarge)
    );
    let one_page = csv.lines().take(1_001).collect::<Vec<_>>().join("\n");
    let document = parse(one_page.as_bytes(), with_format(Format::Csv)).unwrap();
    assert!(
        document.pages[0]
            .markdown
            .ends_with(&format!("| x |{}", "  |".repeat(2_999)))
    );
}
