use stophy_parser::{ParseError, ParseOptions, parse};

#[test]
fn extracts_all_pages_by_default_and_supports_explicit_ranges() {
    let pdf = include_bytes!("fixtures/sample.pdf");

    let document = parse(pdf, ParseOptions::default()).expect("fixture should be readable");
    assert_eq!(document.total_pages, 101);
    assert_eq!(document.pages.len(), 101);
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(document.pages[0].markdown, "First page");

    let last = document
        .pages
        .last()
        .expect("fixture should have a last page");
    assert_eq!(last.number, 101);
    assert_eq!(last.markdown, "Last page");

    let selected = parse(
        pdf,
        ParseOptions {
            pages: Some(2..=2),
            ..ParseOptions::default()
        },
    )
    .expect("second page should be readable");
    assert_eq!(selected.total_pages, 101);
    assert_eq!(selected.pages.len(), 1);
    assert_eq!(selected.pages[0].number, 2);
    assert_eq!(selected.pages[0].markdown, "Astra document\nSecond line");

    assert_eq!(
        parse(b"\x00\x01 invalid PDF", ParseOptions::default()),
        Err(ParseError::InvalidPdf)
    );
    assert_eq!(
        parse(b"not a PDF", ParseOptions::default())
            .map(|document| document.pages[0].markdown.clone()),
        Ok("not a PDF".to_owned())
    );
    assert_eq!(
        parse(
            pdf,
            ParseOptions {
                pages: Some(102..=102),
                ..ParseOptions::default()
            }
        ),
        Err(ParseError::PageOutOfRange {
            page: 102,
            total_pages: 101
        })
    );
}

#[test]
fn marks_larger_and_bold_lines_as_headings() {
    let pdf = include_bytes!("fixtures/headings.pdf");

    let document = parse(pdf, ParseOptions::default()).expect("fixture should be readable");
    let markdown = &document.pages[0].markdown;
    assert!(markdown.starts_with("# Results\n\nThe survey reached"));
    assert!(markdown.contains("census.\n\n## Method details\n\nEach office"));
}

#[test]
fn extracts_a_two_row_table_with_aligned_bold_headers() {
    let pdf = include_bytes!("fixtures/short-table.pdf");
    let document = parse(pdf, ParseOptions::default()).expect("fixture should be readable");
    assert_eq!(
        document.pages[0].markdown,
        concat!(
            "<table>\n",
            "<tr> <td> Load </td> <td> Rate </td> <td> Cost </td> <td> State </td> </tr>\n",
            "<tr> <td> 8 </td> <td> 4.5 </td> <td> $12 </td> <td> Ready </td> </tr>\n",
            "</table>",
        )
    );
}

#[test]
fn extracts_table_rows_from_aligned_boxes() {
    let pdf = include_bytes!("fixtures/boxed-table.pdf");
    let document = parse(pdf, ParseOptions::default()).expect("fixture should be readable");
    assert_eq!(
        document.pages[0].markdown,
        concat!(
            "<table>\n",
            "<tr> <td> Material </td> <td> Density </td> <td> Site </td> </tr>\n",
            "<tr> <td> Aggregate </td> <td> 3.1 </td> <td> North storage building </td> </tr>\n",
            "<tr> <td> Sand </td> <td> 2.5 </td> <td> East yard </td> </tr>\n",
            "</table>",
        )
    );
}

#[test]
fn a_damaged_object_header_is_unreadable_not_a_panic() {
    let mut damaged = std::fs::read("tests/fixtures/headings.pdf").unwrap();
    let at = damaged
        .windows(7)
        .position(|bytes| bytes == b"4 0 obj")
        .unwrap();
    damaged[at + 1] = 0x85;
    for result in [
        parse(&damaged, ParseOptions::default()).map(|document| document.total_pages),
        stophy_parser::page_count(&damaged, None),
    ] {
        assert!(
            matches!(result, Ok(_) | Err(ParseError::InvalidPdf)),
            "{result:?}"
        );
    }
}
