use stophy_parser::{Ocr, ParseOptions, parse};

fn pdf(objects: &[String]) -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = bytes.len();
    let size = objects.len() + 1;
    bytes.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        bytes.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    bytes
}

fn stream(dictionary: &str, content: &str) -> String {
    format!(
        "<< {dictionary} /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    )
}

fn page(contents: usize) -> String {
    format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /XObject << /Im1 7 0 R >> /Font << /F1 8 0 R >> >> /Contents {contents} 0 R >>"
    )
}

#[test]
fn pages_with_images_but_no_text_need_ocr() {
    let document = pdf(&[
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R 6 0 R] /Count 4 >>".to_owned(),
        page(9),
        page(10),
        page(11),
        page(12),
        stream(
            "/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /ASCIIHexDecode",
            "40C0C040>",
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        stream("", "q 200 0 0 200 0 0 cm /Im1 Do Q"),
        stream(
            "",
            "q 200 0 0 200 0 0 cm /Im1 Do Q BT /F1 12 Tf 20 100 Td (Scanned, with a text layer) Tj ET",
        ),
        stream("", ""),
        stream("", "q 10 0 0 10 0 0 cm /Im1 Do Q"),
    ]);
    let pages = parse(&document, ParseOptions::default())
        .expect("PDF should convert")
        .pages;
    let read: Vec<(&str, Ocr)> = pages
        .iter()
        .map(|page| (page.markdown.as_str(), page.ocr))
        .collect();
    assert_eq!(
        read,
        [
            ("", Ocr::Needed),
            ("Scanned, with a text layer", Ocr::NotNeeded),
            ("", Ocr::NotNeeded),
            ("", Ocr::NotNeeded),
        ]
    );
}

#[test]
fn scans_whose_only_text_is_a_header_or_page_number_need_ocr() {
    let document = parse(
        include_bytes!("fixtures/scan-with-page-numbers.pdf"),
        ParseOptions::default(),
    )
    .expect("PDF should convert");
    let read: Vec<(&str, Ocr)> = document
        .pages
        .iter()
        .map(|page| (page.markdown.as_str(), page.ocr))
        .collect();
    assert_eq!(
        read,
        [
            ("County Records Office\n\nPage 1", Ocr::Needed),
            (
                "The minutes of the meeting, typed into the text layer.\n\nPage 2",
                Ocr::NotNeeded
            ),
            ("Page 3", Ocr::NotNeeded),
        ]
    );
}
