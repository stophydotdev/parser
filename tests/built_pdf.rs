use std::io::Write;

use stophy_parser::{ParseError, ParseOptions, parse};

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

type Object = (String, Vec<u8>);

/// A font whose map writes its first letter, 𝜇, twice, as Word does.
fn math_font(at: usize) -> [Object; 3] {
    let map = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
        /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n\
        1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
        2 beginbfchar\n<0001> <D835DF07D835DF07>\n<0002> <004C>\nendbfchar\n\
        endcmap CMapName currentdict /CMap defineresource pop end end\n";
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(map.as_bytes()).unwrap();
    let packed = packed.finish().unwrap();
    [
        (format!("<< /Type /Font /Subtype /Type0 /BaseFont /CambriaMath /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>", at + 2, at + 1), Vec::new()),
        (format!("<< /Filter /FlateDecode /Length {} >>", packed.len()), packed),
        ("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /CambriaMath /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /DW 600 >>".into(), Vec::new()),
    ]
}

fn pdf(objects: &[Object]) -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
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
    let size = objects.len() + 1;
    writeln!(pdf, "xref\n0 {size}\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF"
    )
    .unwrap();
    pdf
}

/// A tagged PDF whose pages read "Page 1 𝜇L" and so on, with `entry` in the structure element
/// of the first page.
fn tagged(pages: usize, entry: &str) -> Vec<u8> {
    let page = |index: usize| 9 + 2 * index;
    let kids: Vec<String> = (0..pages)
        .map(|index| format!("{} 0 R", page(index)))
        .collect();
    let mut objects: Vec<Object> = vec![
        (
            "<< /Type /Catalog /Pages 2 0 R /MarkInfo << /Marked true >> /StructTreeRoot 7 0 R >>"
                .into(),
            Vec::new(),
        ),
        (
            format!(
                "<< /Type /Pages /Kids [{}] /Count {pages} >>",
                kids.join(" ")
            ),
            Vec::new(),
        ),
        (
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
            Vec::new(),
        ),
    ];
    objects.extend(math_font(4));
    objects.extend([
        ("<< /Type /StructTreeRoot /K [8 0 R] >>".into(), Vec::new()),
        (
            format!("<< /Type /StructElem /S /P /P 7 0 R /Pg 9 0 R /K 0 {entry} >>"),
            Vec::new(),
        ),
    ]);
    for index in 0..pages {
        let content = format!(
            "/P << /MCID 0 >> BDC BT /F1 12 Tf 72 700 Td (Page {} ) Tj /F2 12 Tf <00010002> Tj ET EMC",
            index + 1
        );
        objects.extend([
            (format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> >>", page(index) + 1), Vec::new()),
            (format!("<< /Length {} >>", content.len()), content.into_bytes()),
        ]);
    }
    pdf(&objects)
}

fn texts(pdf: &[u8], pages: Option<std::ops::RangeInclusive<usize>>) -> Vec<(usize, String)> {
    let options = ParseOptions {
        pages,
        ..ParseOptions::default()
    };
    let document = parse(pdf, options).unwrap();
    document
        .pages
        .into_iter()
        .map(|page| (page.number, page.markdown))
        .collect()
}

#[test]
fn a_math_letter_mapped_to_itself_twice_is_kept_once() {
    let content = b"BT /F1 12 Tf 72 700 Td (Add 20 ) Tj /F2 12 Tf <00010002> Tj ET";
    let mut objects: Vec<Object> = vec![
        ("<< /Type /Catalog /Pages 2 0 R >>".into(), Vec::new()),
        ("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), Vec::new()),
        ("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>".into(), Vec::new()),
        (format!("<< /Length {} >>", content.len()), content.to_vec()),
        ("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(), Vec::new()),
    ];
    objects.extend(math_font(6));
    assert_eq!(texts(&pdf(&objects), None)[0].1, "Add 20 𝜇L");
}

#[test]
fn a_tagged_pdf_keeps_twice_mapped_letters_on_every_page_and_range() {
    let pdf = tagged(9, "");
    let expected: Vec<(usize, String)> = (1..=9)
        .map(|page| (page, format!("Page {page} 𝜇L")))
        .collect();
    assert_eq!(texts(&pdf, None), expected);
    assert_eq!(texts(&pdf, Some(4..=4)), expected[3..4]);
    assert_eq!(texts(&pdf, Some(6..=20)), expected[5..]);
}

#[test]
fn replacement_text_in_a_structure_tree_replaces_its_page_only() {
    let pdf = tagged(9, "/ActualText (Page one)");
    let pages = texts(&pdf, None);
    assert_eq!(pages[0].1, "Page one");
    assert_eq!(pages[8].1, "Page 9 𝜇L");
    assert_eq!(texts(&pdf, Some(9..=9)), pages[8..]);
}

#[test]
fn a_damaged_page_of_a_tagged_pdf_returns_and_leaves_later_parses_alone() {
    let sound = tagged(9, "");
    let expected = texts(&sound, None);
    for object in 1..=26 {
        let header = format!("\n{object} 0 obj");
        let at = sound
            .windows(header.len())
            .position(|bytes| bytes == header.as_bytes())
            .unwrap();
        for offset in 1..header.len() {
            let mut damaged = sound.clone();
            damaged[at + offset] = 0x85;
            let _ = parse(&damaged, ParseOptions::default());
        }
    }
    assert_eq!(texts(&sound, None), expected);
}

/// Three pages, the first one numbered last, whose page tree sits in an object stream that no
/// cross-reference table lists.
#[test]
fn a_pdf_that_lost_its_object_table_keeps_every_page_and_its_number() {
    let tree = "20 0 << /Type /Pages /Kids [12 0 R 1 0 R 3 0 R] /Count 3 >>";
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(tree.as_bytes()).unwrap();
    let packed = packed.finish().unwrap();
    let mut pdf = b"%PDF-1.5\n10 0 obj\n<< /Type /Catalog /Pages 20 0 R >>\nendobj\n\
        9 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n"
        .to_vec();
    write!(
        pdf,
        "11 0 obj\n<< /Type /ObjStm /N 1 /First 5 /Filter /FlateDecode /Length {} >>\nstream\n",
        packed.len()
    )
    .unwrap();
    pdf.extend(packed);
    pdf.extend(b"\nendstream\nendobj\n");
    for (object, page) in [(1, 2), (3, 3), (12, 1)] {
        let content = format!("BT /F1 12 Tf 72 700 Td (Page {page}) Tj ET");
        write!(
            pdf,
            "{object} 0 obj\n<< /Type /Page /Parent 20 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 9 0 R >> >> >>\nendobj\n\
            {} 0 obj\n<< /Length {} >>\nstream\n{content}\nendstream\nendobj\n",
            object + 1,
            object + 1,
            content.len()
        )
        .unwrap();
    }
    pdf.extend(b"startxref\n0\n%%EOF\n");
    let expected: Vec<(usize, String)> =
        (1..=3).map(|page| (page, format!("Page {page}"))).collect();
    assert_eq!(texts(&pdf, None), expected);
    for page in 1..=3 {
        assert_eq!(texts(&pdf, Some(page..=page)), expected[page - 1..page]);
    }
    assert_eq!(stophy_parser::page_count(&pdf, None), Ok(3));
}

/// The second pair is an element inside another, whose blank text would remove its letters.
#[test]
fn equal_replacement_texts_side_by_side_are_both_kept() {
    let mut objects: Vec<Object> = vec![
        ("<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 6 0 R >>".into(), Vec::new()),
        ("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), Vec::new()),
        ("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R /Resources << /Font << /F1 4 0 R >> >> >>".into(), Vec::new()),
        ("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(), Vec::new()),
    ];
    let words = ["ab", "cd", "ef", "gh"].iter().zip([700, 600, 500, 400]);
    let content: String = words
        .enumerate()
        .map(|(mcid, (word, y))| {
            format!("/P << /MCID {mcid} >> BDC BT /F1 12 Tf 72 {y} Td ({word}) Tj ET EMC\n")
        })
        .collect();
    objects.extend([
        (
            format!("<< /Length {} >>", content.len()),
            content.into_bytes(),
        ),
        ("<< /Type /StructTreeRoot /K [7 0 R] >>".into(), Vec::new()),
        (
            "<< /S /Sect /P 6 0 R /Pg 3 0 R /K [8 0 R 9 0 R 10 0 R] >>".into(),
            Vec::new(),
        ),
        (
            "<< /S /P /P 7 0 R /K 0 /ActualText (16%) >>".into(),
            Vec::new(),
        ),
        (
            "<< /S /P /P 7 0 R /K 1 /ActualText (16%) >>".into(),
            Vec::new(),
        ),
        (
            "<< /S /P /P 7 0 R /K [2 << /S /Span /ActualText ( ) /K 3 >>] /ActualText (outer) >>"
                .into(),
            Vec::new(),
        ),
    ]);
    assert_eq!(
        texts(&pdf(&objects), None)[0].1,
        "16%\n\n16%\n\nouter\n\ngh"
    );
}

#[test]
fn an_unreadable_page_is_left_out_and_the_others_keep_their_numbers() {
    let mut pdf = tagged(3, "");
    let header = b"\n11 0 obj\n<< ";
    let at = pdf.windows(13).position(|bytes| bytes == header).unwrap();
    pdf[at + 10..at + 12].copy_from_slice(b"17");
    let document = parse(&pdf, ParseOptions::default()).unwrap();
    let numbers: Vec<usize> = document.pages.iter().map(|page| page.number).collect();
    assert_eq!((numbers, document.total_pages), (vec![1, 3], 3));
    assert_eq!(document.pages[1].markdown, "Page 3 𝜇L");
    assert!(document.truncated);
    let options = ParseOptions {
        pages: Some(2..=2),
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(&pdf, options),
        Err(ParseError::PageFailed { page: 2 })
    );
}
