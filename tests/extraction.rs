use parser::{Error, Format, Options, parse};

#[test]
fn extracts_all_pages_by_default_and_supports_explicit_ranges() {
    let pdf = include_bytes!("fixtures/sample.pdf");

    let document = parse(pdf, &Options::new()).expect("fixture should be readable");
    assert_eq!(document.format, Format::Pdf);
    assert_eq!(document.title.as_deref(), Some("untitled"));
    assert_eq!(document.total_pages, 101);
    assert_eq!(document.pages.len(), 101);
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(document.pages[0].content, "First page");
    assert!(document.pages.iter().all(|page| !page.needs_ocr));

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

/// A one-page letter-size PDF drawing `content`, which can paint an 8×8 gray image as
/// `/Im0` and write in Helvetica as `/F1`. `catalog` and `trailer` add dictionary entries,
/// and `extra` adds objects numbered from 6.
fn pdf(content: &str, catalog: &str, trailer: &str, extra: &[&[u8]]) -> Vec<u8> {
    let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R \
        /Resources << /XObject << /Im0 4 0 R >> /Font << /F1 3 0 R >> >> >>";
    let mut objects: Vec<Vec<u8>> = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>").into_bytes(),
        format!(
            "<< /Type /Pages /Kids [{} 0 R] /Count 1 >>",
            7 + extra.len()
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        [
            &b"<< /Type /XObject /Subtype /Image /Width 8 /Height 8 /ColorSpace /DeviceGray \
            /BitsPerComponent 8 /Length 64 >>\nstream\n"[..],
            &[0x80; 64],
            b"\nendstream",
        ]
        .concat(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        )
        .into_bytes(),
    ];
    objects.extend(extra.iter().map(|object| object.to_vec()));
    objects.push(page.as_bytes().to_vec());
    let mut file = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(file.len());
        file.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        file.extend_from_slice(object);
        file.extend_from_slice(b"\nendobj\n");
    }
    let xref = file.len();
    file.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        file.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    file.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R {trailer} >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    file
}

fn page(content: &str) -> parser::Page {
    let document = parse(&pdf(content, "", "", &[]), &Options::new()).unwrap();
    document.pages.into_iter().next().unwrap()
}

#[test]
fn a_page_of_images_without_text_needs_ocr() {
    let scanned = page("q 612 0 0 792 0 0 cm /Im0 Do Q");
    assert_eq!((scanned.content.as_str(), scanned.needs_ocr), ("", true));

    let strips = page("q 612 0 0 396 0 0 cm /Im0 Do Q q 612 0 0 396 0 396 cm /Im0 Do Q");
    assert!(strips.needs_ocr);

    let logo = page("q 100 0 0 100 256 346 cm /Im0 Do Q");
    assert!(!logo.needs_ocr);

    let captioned = page("q 612 0 0 792 0 0 cm /Im0 Do Q BT /F1 12 Tf 72 72 Td (Figure 1) Tj ET");
    assert_eq!(
        (captioned.content.as_str(), captioned.needs_ocr),
        ("Figure 1", false)
    );

    assert!(!page("").needs_ocr);
}

#[test]
fn takes_the_title_from_the_information_dictionary_or_xmp() {
    let text = "BT /F1 12 Tf 72 720 Td (Body) Tj ET";
    let title = |bytes: Vec<u8>| parse(&bytes, &Options::new()).unwrap().title;

    let info = pdf(
        text,
        "",
        "/Info 6 0 R",
        &[b"<< /Title (Annual  report\n2024) >>"],
    );
    assert_eq!(title(info).as_deref(), Some("Annual report 2024"));

    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">Field guide</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let metadata = format!(
        "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n{xmp}\nendstream",
        xmp.len()
    );
    let blank_info = pdf(
        text,
        "/Metadata 6 0 R",
        "/Info 7 0 R",
        &[metadata.as_bytes(), b"<< /Title ( ) >>"],
    );
    assert_eq!(title(blank_info).as_deref(), Some("Field guide"));

    assert_eq!(title(pdf(text, "", "", &[])), None);
}
