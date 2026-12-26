//! Aligned PDF text of three or more columns under a bold header reads as a table, even with
//! one data row (#45). Two borderless columns stay text, since they read as two-column prose.

use proptest::prelude::*;
use stophy_parser::Format;

use super::{as_format, markdown, parsed};

/// A one-page PDF that draws each row's cells at fixed columns, the first row in bold.
fn pdf(rows: &[Vec<String>]) -> Vec<u8> {
    let mut content = String::new();
    for (row, cells) in rows.iter().enumerate() {
        let font = if row == 0 { "F2" } else { "F1" };
        for (column, text) in cells.iter().enumerate() {
            let (x, y) = (30 + 90 * column, 360 - 17 * row);
            content.push_str(&format!("BT /{font} 12 Tf {x} {y} Td ({text}) Tj ET\n"));
        }
    }
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 520 400] /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = out.len();
    out.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    out.into_bytes()
}

fn cell() -> impl Strategy<Value = String> {
    prop_oneof!["[A-Z][a-z]{2,7}", "[0-9]{1,4}(\\.[0-9])?"]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn aligned_rows_under_a_bold_header_read_as_a_table(
        rows in (3..6usize, 1..8usize).prop_flat_map(|(columns, rows)| {
            prop::collection::vec(prop::collection::vec(cell(), columns), rows + 1)
        }),
    ) {
        let page = markdown(&parsed(&pdf(&rows), as_format(Format::Pdf)));
        let mut expected = vec!["<table>".to_owned()];
        expected.extend(rows.iter().map(|cells| {
            let cells: Vec<String> = cells.iter().map(|text| format!("<td> {text} </td>")).collect();
            format!("<tr> {} </tr>", cells.join(" "))
        }));
        expected.push("</table>".to_owned());
        prop_assert_eq!(page, expected.join("\n"));
    }
}
