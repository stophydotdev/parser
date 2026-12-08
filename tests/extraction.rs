use parser::{Error, Format, Options, parse};

#[test]
fn extracts_all_pages_by_default_and_supports_explicit_ranges() {
    let pdf = include_bytes!("fixtures/sample.pdf");

    let document = parse(pdf, &Options::new()).expect("fixture should be readable");
    assert_eq!(document.format, Format::Pdf);
    assert_eq!(document.total_pages, 101);
    assert_eq!(document.pages.len(), 101);
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(document.pages[0].content, "First page");

    let last = document
        .pages
        .last()
        .expect("fixture should have a last page");
    assert_eq!(last.number, 101);
    assert_eq!(last.content, "Last page");

    let selected =
        parse(pdf, &Options::new().pages(2..=2)).expect("second page should be readable");
    assert_eq!(selected.total_pages, 101);
    assert_eq!(selected.pages.len(), 1);
    assert_eq!(selected.pages[0].number, 2);
    assert_eq!(selected.pages[0].content, "Astra document\nSecond line");

    assert_eq!(
        parse(b"invalid PDF", &Options::new().format(Format::Pdf)),
        Err(Error::InvalidPdf)
    );
    assert_eq!(
        parse(pdf, &Options::new().pages(102..=102)),
        Err(Error::PageOutOfRange {
            page: 102,
            total_pages: 101
        })
    );
}

#[test]
fn marks_larger_and_bold_lines_as_headings() {
    let pdf = include_bytes!("fixtures/headings.pdf");

    let document = parse(pdf, &Options::new()).expect("fixture should be readable");
    let markdown = &document.pages[0].content;
    assert!(markdown.starts_with("# Results\n\nThe survey reached"));
    assert!(markdown.contains("census.\n\n## Method details\n\nEach office"));
}
