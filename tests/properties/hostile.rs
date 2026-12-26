//! Hostile shapes convert within the caller's output budget or are refused (#97).

use proptest::prelude::*;
use stophy_parser::{Format, ParseError, ParseOptions, parse};

use super::{as_format, zip};

const BUDGET: usize = 1 << 20;

fn within_budget(bytes: &[u8], format: Option<Format>) -> Result<(), TestCaseError> {
    let options = ParseOptions {
        input_format: format,
        max_output_bytes: Some(BUDGET),
        ..ParseOptions::default()
    };
    match parse(bytes, options) {
        Ok(document) => {
            let total: usize = document.pages.iter().map(|page| page.markdown.len()).sum();
            prop_assert!(total <= BUDGET, "{total} bytes past a budget of {BUDGET}");
        }
        Err(
            ParseError::TooLarge
            | ParseError::OutputTooLarge {
                max_output_bytes: BUDGET,
            },
        ) => {}
        Err(error) => prop_assert!(false, "unexpected {error:?}"),
    }
    Ok(())
}

const ODS: &str = "application/vnd.oasis.opendocument.spreadsheet";
const NAMESPACES: &str = concat!(
    r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
    r#"xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" "#,
    r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0""#
);

fn ods(rows: usize, columns: usize, text: &str) -> Vec<u8> {
    let body = format!(
        r#"<table:table table:name="S"><table:table-row table:number-rows-repeated="{rows}"><table:table-cell table:number-columns-repeated="{columns}"><text:p>{text}</text:p></table:table-cell></table:table-row></table:table>"#
    );
    let content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {NAMESPACES}><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"#
    );
    zip(&[("mimetype", ODS.to_owned()), ("content.xml", content)])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn a_wide_header_over_short_rows_stays_in_budget(width in 1..4_000usize, rows in 1..4_000usize) {
        let mut csv = "h,".repeat(width - 1) + "h\n";
        csv.push_str(&"x\n".repeat(rows));
        within_budget(csv.as_bytes(), Some(Format::Csv))?;
    }

    #[test]
    fn repeated_spreadsheet_cells_stay_in_budget(
        rows in 1..100_000usize,
        columns in 1..20_000usize,
        length in 0..2_000usize,
    ) {
        within_budget(&ods(rows, columns, &"x".repeat(length)), Some(Format::Ods))?;
    }

    #[test]
    fn bracket_heavy_text_converts(open in 0..100_000usize, close in 0..100_000usize, kind in 0..3usize) {
        let inner = ["[", "[a](", "!["][kind];
        let text = format!("# T\n\n{}x{}", inner.repeat(open), "](u)".repeat(close));
        let document = parse(text.as_bytes(), as_format(Format::Markdown)).unwrap();
        prop_assert!(document.links.len() <= close);
    }
}
