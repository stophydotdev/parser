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

#[test]
fn a_math_letter_mapped_to_itself_twice_is_kept_once() {
    use std::io::Write;
    let map = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
        /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n\
        1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
        2 beginbfchar\n<0001> <D835DF07D835DF07>\n<0002> <004C>\nendbfchar\n\
        endcmap CMapName currentdict /CMap defineresource pop end end\n";
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(map.as_bytes()).unwrap();
    let packed = packed.finish().unwrap();
    let content = "BT /F1 12 Tf 72 700 Td (Add 20 ) Tj /F2 12 Tf <00010002> Tj ET";
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let objects: [(String, &[u8]); 8] = [
        ("<< /Type /Catalog /Pages 2 0 R >>".into(), b""),
        ("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), b""),
        ("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>".into(), b""),
        (format!("<< /Length {} >>", content.len()), content.as_bytes()),
        ("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(), b""),
        ("<< /Type /Font /Subtype /Type0 /BaseFont /CambriaMath /Encoding /Identity-H /DescendantFonts [8 0 R] /ToUnicode 7 0 R >>".into(), b""),
        (format!("<< /Filter /FlateDecode /Length {} >>", packed.len()), &packed),
        ("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /CambriaMath /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /DW 600 >>".into(), b""),
    ];
    let mut offsets = Vec::new();
    for (index, (dictionary, data)) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{dictionary}", index + 1).unwrap();
        if !data.is_empty() {
            pdf.extend_from_slice(b"stream\n");
            pdf.extend_from_slice(data);
            pdf.extend_from_slice(b"\nendstream\n");
        }
        pdf.extend_from_slice(b"endobj\n");
    }
    let table = pdf.len();
    writeln!(pdf, "xref\n0 9\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Size 9 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF"
    )
    .unwrap();
    let document = parse(&pdf, ParseOptions::default()).unwrap();
    assert_eq!(document.pages[0].markdown, "Add 20 𝜇L");
}
