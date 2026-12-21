//! Office cells and slides show their text as written (#48, #49).

use proptest::prelude::*;
use stophy_parser::Format;

use super::{as_format, in_order, markdown, parsed, unescaped, xml, zip};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn relationships(inner: &str) -> String {
    format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inner}</Relationships>"#
    )
}

fn workbook(rows: &[Vec<String>]) -> Vec<u8> {
    let mut cells = String::new();
    for (row, values) in rows.iter().enumerate() {
        cells.push_str(&format!(r#"<row r="{}">"#, row + 1));
        for (column, text) in values.iter().enumerate() {
            let column = char::from(b'A' + u8::try_from(column).unwrap());
            cells.push_str(&format!(
                r#"<c r="{column}{}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                row + 1,
                xml(text)
            ));
        }
        cells.push_str("</row>");
    }
    zip(&[
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.to_owned(),
        ),
        (
            "_rels/.rels",
            relationships(&format!(r#"<Relationship Id="rId1" Type="{RELATIONSHIPS}/officeDocument" Target="xl/workbook.xml"/>"#)),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{RELATIONSHIPS}"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            relationships(&format!(r#"<Relationship Id="rId1" Type="{RELATIONSHIPS}/worksheet" Target="worksheets/sheet1.xml"/>"#)),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{cells}</sheetData></worksheet>"#),
        ),
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn cell_text_reads_as_typed_even_when_it_looks_like_markup(
        rows in (1..5usize).prop_flat_map(|columns| {
            prop::collection::vec(
                prop::collection::vec("[a-z]{1,4}([<>/=\"'&*_` ]{0,2}[a-z]{1,4}){0,4}", columns),
                1..6,
            )
        }),
    ) {
        let page = markdown(&parsed(&workbook(&rows), as_format(Format::Xlsx)));
        let spaced = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let seen = spaced(&unescaped(&page));
        let cells: Vec<String> = rows.iter().flatten().map(|cell| spaced(cell)).collect();
        prop_assert!(in_order(&seen, &cells), "{page}");
    }
}
