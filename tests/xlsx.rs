use std::io::{Cursor, Write};

use parser::{ExtractError, ExtractOptions, Format, extract};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

struct Sheet<'a> {
    name: &'a str,
    state: &'a str,
    xml: &'a str,
}

fn sheet<'a>(name: &'a str, xml: &'a str) -> Sheet<'a> {
    Sheet {
        name,
        state: "visible",
        xml,
    }
}

/// Builds a workbook. Style `i + 1` uses `formats[i]`: a custom code, or a built-in id when
/// the code is empty.
fn workbook(sheets: &[Sheet<'_>], strings: &[&str], formats: &[(u32, &str)]) -> Vec<u8> {
    workbook_with(sheets, strings, formats, "")
}

fn workbook_with(
    sheets: &[Sheet<'_>],
    strings: &[&str],
    formats: &[(u32, &str)],
    workbook_properties: &str,
) -> Vec<u8> {
    let mut parts = vec![
        (
            "[Content_Types].xml".to_owned(),
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.to_owned(),
        ),
        (
            "_rels/.rels".to_owned(),
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RELATIONSHIPS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ),
    ];
    let mut entries = String::new();
    let mut relationships = format!(
        r#"<Relationship Id="strings" Type="{RELATIONSHIPS}/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="styles" Type="{RELATIONSHIPS}/styles" Target="/xl/styles.xml"/>"#
    );
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index + 1;
        entries.push_str(&format!(
            r#"<sheet name="{}" sheetId="{number}" state="{}" r:id="rId{number}"/>"#,
            sheet.name, sheet.state
        ));
        relationships.push_str(&format!(
            r#"<Relationship Id="rId{number}" Type="{RELATIONSHIPS}/worksheet" Target="worksheets/sheet{number}.xml"/>"#
        ));
        parts.push((
            format!("xl/worksheets/sheet{number}.xml"),
            format!(r#"<worksheet xmlns="{MAIN}">{}</worksheet>"#, sheet.xml),
        ));
    }
    parts.push((
        "xl/workbook.xml".to_owned(),
        format!(
            r#"<workbook xmlns="{MAIN}" xmlns:r="{RELATIONSHIPS}"><workbookPr {workbook_properties}/><sheets>{entries}</sheets></workbook>"#
        ),
    ));
    parts.push((
        "xl/_rels/workbook.xml.rels".to_owned(),
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relationships}</Relationships>"#
        ),
    ));
    let items: String = strings
        .iter()
        .map(|text| format!("<si>{text}</si>"))
        .collect();
    parts.push((
        "xl/sharedStrings.xml".to_owned(),
        format!(r#"<sst xmlns="{MAIN}">{items}</sst>"#),
    ));
    let codes: String = formats
        .iter()
        .filter(|(_, code)| !code.is_empty())
        .map(|(id, code)| format!(r#"<numFmt numFmtId="{id}" formatCode="{code}"/>"#))
        .collect();
    let styles: String = formats
        .iter()
        .map(|(id, _)| format!(r#"<xf numFmtId="{id}"/>"#))
        .collect();
    parts.push((
        "xl/styles.xml".to_owned(),
        format!(
            r#"<styleSheet xmlns="{MAIN}"><numFmts>{codes}</numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs><xf numFmtId="0"/>{styles}</cellXfs></styleSheet>"#
        ),
    ));
    package(&parts)
}

fn package(parts: &[(String, String)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (path, content) in parts {
        zip.start_file(path.as_str(), options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn markdown(xlsx: &[u8]) -> Vec<String> {
    extract(xlsx, ExtractOptions::default())
        .unwrap()
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

#[test]
fn detects_workbooks_and_renders_visible_sheets_in_order() {
    let hidden = Sheet {
        name: "Hidden",
        state: "hidden",
        xml: r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#,
    };
    let xlsx = workbook(
        &[
            sheet(
                "Sales &amp; Costs",
                r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>3</v></c></row></sheetData>"#,
            ),
            hidden,
            sheet("Empty", ""),
        ],
        &["<t>Region</t>", "<t>Units</t>", "<t>North</t>"],
        &[],
    );
    assert_eq!(Format::detect(&xlsx), Some(Format::Xlsx));
    let document = extract(&xlsx, ExtractOptions::default()).unwrap();
    assert_eq!(document.total_pages, 2);
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(
        document.pages[0].markdown,
        "# Sales & Costs\n\n| Region | Units |\n| --- | --- |\n| North | 3 |"
    );
    assert_eq!(document.pages[1].markdown, "# Empty");

    let second = extract(
        &xlsx,
        ExtractOptions {
            pages: Some(2..=2),
            ..ExtractOptions::default()
        },
    )
    .unwrap();
    assert_eq!(second.pages.len(), 1);
    assert_eq!(second.pages[0].number, 2);
    assert_eq!(
        extract(
            &xlsx,
            ExtractOptions {
                pages: Some(3..=3),
                ..ExtractOptions::default()
            }
        ),
        Err(ExtractError::PageOutOfRange {
            page: 3,
            total_pages: 2
        })
    );
}

#[test]
fn reads_every_cell_type() {
    let xlsx = workbook(
        &[sheet(
            "Types",
            r#"<sheetData>
              <row r="1"><c r="A1" t="inlineStr"><is><t>Kind</t></is></c><c r="B1" t="inlineStr"><is><t>Value</t></is></c></row>
              <row r="2"><c r="A2" t="inlineStr"><is><t>rich</t></is></c><c r="B2" t="s"><v>0</v></c></row>
              <row r="3"><c r="A3" t="inlineStr"><is><t>boolean</t></is></c><c r="B3" t="b"><v>1</v></c></row>
              <row r="4"><c r="A4" t="inlineStr"><is><t>error</t></is></c><c r="B4" t="e"><f>1/0</f><v>#DIV/0!</v></c></row>
              <row r="5"><c r="A5" t="inlineStr"><is><t>formula</t></is></c><c r="B5" t="str"><f>A1&amp;"!"</f><v>Kind!</v></c></row>
              <row r="6"><c r="A6" t="inlineStr"><is><t>cached sum</t></is></c><c r="B6"><f>SUM(1,2)</f><v>3</v></c></row>
              <row r="7"><c r="A7" t="inlineStr"><is><t xml:space="preserve">  line
break _x000D_and | pipe </t></is></c><c r="B7" t="inlineStr"><is><t>A &amp; B &#8212; C</t></is></c></row>
            </sheetData>"#,
        )],
        &[
            r#"<r><rPr><b/></rPr><t>Bold</t></r><r><t xml:space="preserve"> text</t></r><rPh sb="0" eb="1"><t>ignored</t></rPh>"#,
        ],
        &[],
    );
    assert_eq!(
        markdown(&xlsx),
        [
            "# Types\n\n| Kind | Value |\n| --- | --- |\n| rich | Bold text |\n| boolean | TRUE |\n| error | #DIV/0! |\n| formula | Kind! |\n| cached sum | 3 |\n| line break and \\| pipe | A & B — C |"
        ]
    );
}

#[test]
fn renders_numbers_with_their_formats() {
    let row = |row: usize, style: usize, value: &str| {
        format!(
            r#"<row r="{row}"><c r="A{row}" t="inlineStr"><is><t>{style}</t></is></c><c r="B{row}" s="{style}"><v>{value}</v></c></row>"#
        )
    };
    let rows = [
        row(1, 0, "0.30000000000000004"),
        row(2, 1, "1234567.891"),
        row(3, 2, "0.1234"),
        row(4, 3, "-1234.5"),
        row(5, 4, "45292"),
        row(6, 5, "45292.75"),
        row(7, 6, "0.5"),
        row(8, 7, "1234.5"),
        row(9, 8, "-1234.5"),
        row(10, 9, "2134"),
        row(11, 10, "12345678"),
        row(12, 11, "0"),
    ];
    let xml = format!("<sheetData>{}</sheetData>", rows.concat());
    let xlsx = workbook(
        &[sheet("Formats", &xml)],
        &[],
        &[
            (3, ""),
            (10, ""),
            (7, ""),
            (14, ""),
            (164, "yyyy-mm-dd hh:mm"),
            (165, "h:mm AM/PM"),
            (166, "[$€-407]#,##0.00"),
            (167, "#,##0.00;[Red]\\(#,##0.00\\)"),
            (168, "00000"),
            (169, "0.0,,&quot; M&quot;"),
            (44, ""),
        ],
    );
    let expected = [
        "| 0 | 0.3 |",
        "| --- | --- |",
        "| 1 | 1,234,568 |",
        "| 2 | 12.34% |",
        "| 3 | ($1,234.50) |",
        "| 4 | 1/1/2024 |",
        "| 5 | 2024-01-01 18:00 |",
        "| 6 | 12:00 PM |",
        "| 7 | €1,234.50 |",
        "| 8 | (1,234.50) |",
        "| 9 | 02134 |",
        "| 10 | 12.3 M |",
        "| 11 | $- |",
    ];
    assert_eq!(
        markdown(&xlsx),
        [format!("# Formats\n\n{}", expected.join("\n"))]
    );
}

#[test]
fn honors_the_1904_date_system() {
    let xlsx = workbook_with(
        &[sheet(
            "Dates",
            r#"<sheetData><row r="1"><c r="A1" s="1"><v>0</v></c><c r="B1" s="1"><v>366</v></c></row></sheetData>"#,
        )],
        &[],
        &[(164, "yyyy-mm-dd")],
        r#"date1904="1""#,
    );
    assert_eq!(
        markdown(&xlsx),
        ["# Dates\n\n| 1904-01-01 | 1905-01-01 |\n| --- | --- |"]
    );
}

#[test]
fn merged_cells_show_their_value_once() {
    let xlsx = workbook(
        &[sheet(
            "Merged",
            r#"<sheetData>
              <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>1</v></c><c r="D1" t="s"><v>1</v></c></row>
              <row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2" t="s"><v>2</v></c><c r="C2" t="s"><v>3</v></c><c r="D2" t="s"><v>3</v></c></row>
              <row r="3"><c r="A3" t="s"><v>4</v></c><c r="B3"><v>1</v></c><c r="C3"><v>2</v></c><c r="D3"/></row>
            </sheetData>
            <mergeCells count="3"><mergeCell ref="A1:A2"/><mergeCell ref="B1:D1"/><mergeCell ref="C2:D2"/></mergeCells>"#,
        )],
        &[
            "<t>State</t>",
            "<t>Schools</t>",
            "<t>Public</t>",
            "<t>Private</t>",
            "<t>Ohio</t>",
        ],
        &[],
    );
    assert_eq!(
        markdown(&xlsx),
        [
            "# Merged\n\n| State | Schools |  |\n| --- | --- | --- |\n|  | Public | Private |\n| Ohio | 1 | 2 |"
        ]
    );
}

#[test]
fn skips_hidden_rows_and_columns() {
    let xlsx = workbook(
        &[sheet(
            "Hidden",
            r#"<cols><col min="2" max="3" hidden="1"/></cols><sheetData>
              <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>1</v></c><c r="C1"><v>2</v></c><c r="D1" t="s"><v>1</v></c></row>
              <row r="2" hidden="1"><c r="A2" t="s"><v>2</v></c><c r="D2"><v>3</v></c></row>
              <row r="3"><c r="A3" t="s"><v>3</v></c><c r="D3"><v>4</v></c></row>
            </sheetData>"#,
        )],
        &[
            "<t>Name</t>",
            "<t>Score</t>",
            "<t>secret</t>",
            "<t>shown</t>",
        ],
        &[],
    );
    assert_eq!(
        markdown(&xlsx),
        ["# Hidden\n\n| Name | Score |\n| --- | --- |\n| shown | 4 |"]
    );
}

#[test]
fn titles_and_notes_frame_a_trimmed_table() {
    let xlsx = workbook(
        &[sheet(
            "Report",
            r#"<sheetData>
              <row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" s="0"/><c r="D2" s="0"/></row>
              <row r="4"><c r="B4" t="s"><v>1</v></c><c r="D4" t="s"><v>2</v></c><c r="F4" s="0"/></row>
              <row r="5"><c r="B5" t="s"><v>3</v></c><c r="D5"><v>12</v></c></row>
              <row r="7"><c r="B7" t="s"><v>4</v></c></row>
              <row r="8"><c t="s"><v>5</v></c></row>
            </sheetData>"#,
        )],
        &[
            "<t>Table 1. Enrollment</t>",
            "<t>Year</t>",
            "<t>Students</t>",
            "<t>2024</t>",
            "<t>Source: survey.</t>",
            "<t>Note.</t>",
        ],
        &[],
    );
    assert_eq!(
        markdown(&xlsx),
        [
            "# Report\n\nTable 1. Enrollment\n\n| Year | Students |\n| --- | --- |\n| 2024 | 12 |\n\nSource: survey.\n\nNote."
        ]
    );
}

#[test]
fn single_column_sheets_read_as_paragraphs() {
    let xlsx = workbook(
        &[sheet(
            "Notes",
            r#"<sheetData><row><c t="inlineStr"><is><t>First</t></is></c></row><row><c t="inlineStr"><is><t>Second</t></is></c></row></sheetData>"#,
        )],
        &[],
        &[],
    );
    assert_eq!(markdown(&xlsx), ["# Notes\n\nFirst\n\nSecond"]);
}

#[test]
fn rejects_broken_and_oversized_workbooks() {
    let broken = workbook(
        &[sheet(
            "Broken",
            "<sheetData><row><c><v>1</v></x></row></sheetData>",
        )],
        &[],
        &[],
    );
    assert_eq!(
        extract(&broken, ExtractOptions::default()),
        Err(ExtractError::InvalidWorkbook)
    );

    let diagonal: String = (1..=2100)
        .map(|row| {
            format!(
                r#"<row r="{row}"><c r="{}{row}"><v>1</v></c></row>"#,
                column(row)
            )
        })
        .collect();
    let sparse = workbook(
        &[sheet(
            "Sparse",
            &format!("<sheetData>{diagonal}</sheetData>"),
        )],
        &[],
        &[],
    );
    assert_eq!(
        extract(&sparse, ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );

    let long = format!("<t>{}</t>", "x".repeat(1 << 20));
    let repeated: String = (1..=300)
        .map(|row| format!(r#"<row r="{row}"><c r="A{row}" t="s"><v>0</v></c><c r="B{row}" t="s"><v>0</v></c></row>"#))
        .collect();
    let amplified = workbook(
        &[sheet(
            "Amplified",
            &format!("<sheetData>{repeated}</sheetData>"),
        )],
        &[&long],
        &[],
    );
    assert_eq!(
        extract(&amplified, ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );
}

fn column(mut number: usize) -> String {
    let mut letters = Vec::new();
    while number > 0 {
        letters.push(b'A' + ((number - 1) % 26) as u8);
        number = (number - 1) / 26;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap()
}
