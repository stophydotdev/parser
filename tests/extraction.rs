use parser::{ExtractError, ExtractOptions, extract};

#[test]
fn extracts_all_pages_by_default_and_supports_explicit_ranges() {
    let pdf = include_bytes!("fixtures/sample.pdf");

    let document = extract(pdf, ExtractOptions::default()).expect("fixture should be readable");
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

    let selected = extract(
        pdf,
        ExtractOptions {
            pages: Some(2..=2),
            ..ExtractOptions::default()
        },
    )
    .expect("second page should be readable");
    assert_eq!(selected.total_pages, 101);
    assert_eq!(selected.pages.len(), 1);
    assert_eq!(selected.pages[0].number, 2);
    assert_eq!(selected.pages[0].markdown, "Astra document\nSecond line");

    assert_eq!(
        extract(b"\x00\x01 invalid PDF", ExtractOptions::default()),
        Err(ExtractError::InvalidPdf)
    );
    assert_eq!(
        extract(b"not a PDF", ExtractOptions::default())
            .map(|document| document.pages[0].markdown.clone()),
        Ok("not a PDF".to_owned())
    );
    assert_eq!(
        extract(
            pdf,
            ExtractOptions {
                pages: Some(102..=102),
                ..ExtractOptions::default()
            }
        ),
        Err(ExtractError::PageOutOfRange {
            page: 102,
            total_pages: 101
        })
    );
}

#[test]
fn marks_larger_and_bold_lines_as_headings() {
    let pdf = include_bytes!("fixtures/headings.pdf");

    let document = extract(pdf, ExtractOptions::default()).expect("fixture should be readable");
    let markdown = &document.pages[0].markdown;
    assert!(markdown.starts_with("# Results\n\nThe survey reached"));
    assert!(markdown.contains("census.\n\n## Method details\n\nEach office"));
}
