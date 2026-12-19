use std::io::{Cursor, Write};

use stophy_parser::{Format, ParseError, ParseOptions, page_count, parse};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const BROKEN: &str = "<sheetData><row><c><v>1</v></x></row></sheetData>";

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

fn workbook(sheets: &[Sheet<'_>], strings: &[&str], formats: &[(u32, &str)]) -> Vec<u8> {
    package(&workbook_parts(sheets, strings, formats, ""))
}

/// Style `i + 1` uses `formats[i]`: a custom code, or a built-in id when the code is empty.
fn workbook_parts(
    sheets: &[Sheet<'_>],
    strings: &[&str],
    formats: &[(u32, &str)],
    workbook_properties: &str,
) -> Vec<(String, String)> {
    let mut parts = vec![
        (
            "[Content_Types].xml".to_owned(),
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.to_owned(),
        ),
        (
            "_rels/.rels".to_owned(),
            relationships(&format!(r#"<Relationship Id="rId1" Type="{RELATIONSHIPS}/officeDocument" Target="xl/workbook.xml"/>"#)),
        ),
    ];
    let mut entries = String::new();
    let mut links = format!(
        r#"<Relationship Id="strings" Type="{RELATIONSHIPS}/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="styles" Type="{RELATIONSHIPS}/styles" Target="/xl/styles.xml"/>"#
    );
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index + 1;
        entries.push_str(&format!(
            r#"<sheet name="{}" sheetId="{number}" state="{}" r:id="rId{number}"/>"#,
            sheet.name, sheet.state
        ));
        links.push_str(&format!(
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
        relationships(&links),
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
    parts
}

fn styled_parts(sheet: Sheet<'_>, style_sheet: &str) -> Vec<(String, String)> {
    let mut parts = workbook_parts(&[sheet], &[], &[], "");
    for (path, xml) in &mut parts {
        if path == "xl/styles.xml" {
            *xml = format!(r#"<styleSheet xmlns="{MAIN}">{style_sheet}</styleSheet>"#);
        }
    }
    parts
}

fn relationships(inner: &str) -> String {
    format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inner}</Relationships>"#
    )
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
    parse(xlsx, ParseOptions::default())
        .unwrap()
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

fn text_cell(reference: &str, style: u32, text: &str) -> String {
    format!(r#"<c r="{reference}" s="{style}" t="inlineStr"><is><t>{text}</t></is></c>"#)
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
    let document = parse(&xlsx, ParseOptions::default()).unwrap();
    assert_eq!(document.total_pages, 2);
    assert_eq!(page_count(&xlsx, None), Ok(2));
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(
        document.pages[0].markdown,
        "# Sales & Costs\n\n| Region | Units |\n| --- | --- |\n| North | 3 |"
    );
    assert_eq!(document.pages[1].markdown, "");

    let second = parse(
        &xlsx,
        ParseOptions {
            pages: Some(2..=2),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(second.pages.len(), 1);
    assert_eq!(second.pages[0].number, 2);
    assert_eq!(
        parse(
            &xlsx,
            ParseOptions {
                pages: Some(3..=3),
                ..ParseOptions::default()
            }
        ),
        Err(ParseError::PageOutOfRange {
            page: 3,
            total_pages: 2
        })
    );
}

#[test]
fn detects_workbooks_typed_only_by_their_extension() {
    let xlsx = package(&[
        (
            "[Content_Types].xml".to_owned(),
            "\u{feff}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\" /><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\" /><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\" /></Types>".to_owned(),
        ),
        (
            "_rels/.rels".to_owned(),
            format!("\u{feff}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Type=\"{RELATIONSHIPS}/officeDocument\" Target=\"/xl/workbook.xml\" Id=\"R1\" /></Relationships>"),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            relationships(&format!("<Relationship Type=\"{RELATIONSHIPS}/worksheet\" Target=\"/xl/worksheets/sheet1.xml\" Id=\"rId2\" />")),
        ),
        (
            "xl/workbook.xml".to_owned(),
            format!("<x:workbook xmlns:r=\"{RELATIONSHIPS}\" xmlns:x=\"{MAIN}\"><x:sheets><x:sheet name=\"Data\" sheetId=\"2\" r:id=\"rId2\" /></x:sheets></x:workbook>"),
        ),
        (
            "xl/worksheets/sheet1.xml".to_owned(),
            format!("<x:worksheet xmlns:x=\"{MAIN}\"><x:sheetData><x:row r=\"1\"><x:c r=\"A1\" t=\"inlineStr\"><x:is><x:t>Year</x:t></x:is></x:c><x:c r=\"B1\"><x:v>2022</x:v></x:c></x:row></x:sheetData></x:worksheet>"),
        ),
    ]);
    assert_eq!(Format::detect(&xlsx), Some(Format::Xlsx));
    assert_eq!(markdown(&xlsx), ["| Year | 2022 |\n| --- | --- |"]);
}

#[test]
fn sheets_render_their_cells() {
    let cases: [(&str, &str, &[&str], &str); 5] = [
        (
            "every cell type",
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
            &[
                r#"<r><rPr><b/></rPr><t>Bold</t></r><r><t xml:space="preserve"> text</t></r><rPh sb="0" eb="1"><t>ignored</t></rPh>"#,
            ],
            "| Kind | Value |\n| --- | --- |\n| rich | **Bold** text |\n| boolean | TRUE |\n| error | #DIV/0! |\n| formula | Kind! |\n| cached sum | 3 |\n| line break and \\| pipe | A & B — C |",
        ),
        (
            "merged cells show their value once",
            r#"<sheetData>
              <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>1</v></c><c r="D1" t="s"><v>1</v></c></row>
              <row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2" t="s"><v>2</v></c><c r="C2" t="s"><v>3</v></c><c r="D2" t="s"><v>3</v></c></row>
              <row r="3"><c r="A3" t="s"><v>4</v></c><c r="B3"><v>1</v></c><c r="C3"><v>2</v></c><c r="D3"/></row>
            </sheetData>
            <mergeCells count="3"><mergeCell ref="A1:A2"/><mergeCell ref="B1:D1"/><mergeCell ref="C2:D2"/></mergeCells>"#,
            &[
                "<t>State</t>",
                "<t>Schools</t>",
                "<t>Public</t>",
                "<t>Private</t>",
                "<t>Ohio</t>",
            ],
            "| State | Schools |  |\n| --- | --- | --- |\n|  | Public | Private |\n| Ohio | 1 | 2 |",
        ),
        (
            "hidden rows and columns are skipped",
            r#"<cols><col min="2" max="3" hidden="1"/></cols><sheetData>
              <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>1</v></c><c r="C1"><v>2</v></c><c r="D1" t="s"><v>1</v></c></row>
              <row r="2" hidden="1"><c r="A2" t="s"><v>2</v></c><c r="D2"><v>3</v></c></row>
              <row r="3"><c r="A3" t="s"><v>3</v></c><c r="D3"><v>4</v></c></row>
            </sheetData>"#,
            &[
                "<t>Name</t>",
                "<t>Score</t>",
                "<t>secret</t>",
                "<t>shown</t>",
            ],
            "| Name | Score |\n| --- | --- |\n| shown | 4 |",
        ),
        (
            "titles and notes frame a trimmed table",
            r#"<sheetData>
              <row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" s="0"/><c r="D2" s="0"/></row>
              <row r="4"><c r="B4" t="s"><v>1</v></c><c r="D4" t="s"><v>2</v></c><c r="F4" s="0"/></row>
              <row r="5"><c r="B5" t="s"><v>3</v></c><c r="D5"><v>12</v></c></row>
              <row r="7"><c r="B7" t="s"><v>4</v></c></row>
              <row r="8"><c t="s"><v>5</v></c></row>
            </sheetData>"#,
            &[
                "<t>Table 1. Enrollment</t>",
                "<t>Year</t>",
                "<t>Students</t>",
                "<t>2024</t>",
                "<t>Source: survey.</t>",
                "<t>Note.</t>",
            ],
            "Table 1. Enrollment\n\n| Year | Students |\n| --- | --- |\n| 2024 | 12 |\n\nSource: survey.\n\nNote.",
        ),
        (
            "single column sheets read as paragraphs",
            r#"<sheetData><row><c t="inlineStr"><is><t>First</t></is></c></row><row><c t="inlineStr"><is><t>Second</t></is></c></row></sheetData>"#,
            &[],
            "First\n\nSecond",
        ),
    ];
    for (name, xml, strings, expected) in cases {
        let xlsx = workbook(&[sheet("Sheet", xml)], strings, &[]);
        assert_eq!(markdown(&xlsx), [expected], "{name}");
    }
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
    assert_eq!(markdown(&xlsx), [expected.join("\n")]);
}

#[test]
fn honors_the_1904_date_system() {
    let xlsx = package(&workbook_parts(
        &[sheet(
            "Dates",
            r#"<sheetData><row r="1"><c r="A1" s="1"><v>0</v></c><c r="B1" s="1"><v>366</v></c></row></sheetData>"#,
        )],
        &[],
        &[(164, "yyyy-mm-dd")],
        r#"date1904="1""#,
    ));
    assert_eq!(
        markdown(&xlsx),
        ["| 1904-01-01 | 1905-01-01 |\n| --- | --- |"]
    );
}

#[test]
fn rejects_broken_and_oversized_workbooks() {
    let long = format!("<t>{}</t>", "x".repeat(1 << 20));
    let repeated: String = (1..=300)
        .map(|row| format!(r#"<row r="{row}"><c r="A{row}" t="s"><v>0</v></c><c r="B{row}" t="s"><v>0</v></c></row>"#))
        .collect();
    let amplified = format!("<sheetData>{repeated}</sheetData>");
    let sparse = threaded(&diagonal(1500));
    let cases = [
        (
            "broken sheet",
            workbook(&[sheet("Broken", BROKEN)], &[], &[]),
            ParseError::InvalidWorkbook,
        ),
        (
            "sparse sheet",
            workbook(&[sheet("Sparse", &diagonal(2100))], &[], &[]),
            ParseError::TooLarge,
        ),
        (
            "amplified shared string",
            workbook(&[sheet("Amplified", &amplified)], &[&long], &[]),
            ParseError::TooLarge,
        ),
        (
            "threaded sheets share one budget",
            workbook(&[sheet("One", &sparse), sheet("Two", &sparse)], &[], &[]),
            ParseError::TooLarge,
        ),
        (
            "broken sheet between threaded sheets",
            workbook(
                &[
                    sheet("One", &sparse),
                    sheet("Broken", BROKEN),
                    sheet("Three", &sparse),
                ],
                &[],
                &[],
            ),
            ParseError::InvalidWorkbook,
        ),
    ];
    for (name, xlsx, error) in cases {
        assert_eq!(parse(&xlsx, ParseOptions::default()), Err(error), "{name}");
    }
}

#[test]
fn sheets_on_several_threads_keep_their_order() {
    let text = |text: &str| {
        threaded(&format!(
            r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>{text}</t></is></c></row></sheetData>"#
        ))
    };
    let named = workbook(
        &[sheet("One", &text("First")), sheet("Two", &text("Second"))],
        &[],
        &[],
    );
    assert_eq!(markdown(&named), ["# One\n\nFirst", "# Two\n\nSecond"]);
}

/// Pads a sheet past the size from which a workbook converts its sheets on several threads.
fn threaded(xml: &str) -> String {
    format!("{xml}<!--{}-->", " ".repeat(200 << 10))
}

fn diagonal(size: usize) -> String {
    let rows: String = (1..=size)
        .map(|row| {
            format!(
                r#"<row r="{row}"><c r="{}{row}"><v>1</v></c></row>"#,
                column(row)
            )
        })
        .collect();
    format!("<sheetData>{rows}</sheetData>")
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

#[test]
fn cell_styles_shape_the_markdown() {
    let bold = |row: usize| {
        format!(
            r#"<row r="{row}"><c r="A{row}" s="1"><v>{row}</v></c><c r="B{row}" s="1"><v>2</v></c></row>"#
        )
    };
    let row = |number: u32, cells: &[(u32, &str)]| {
        let cells: String = cells
            .iter()
            .enumerate()
            .map(|(index, (style, text))| {
                let letter = char::from(b'A' + index as u8);
                text_cell(&format!("{letter}{number}"), *style, text)
            })
            .collect();
        format!(r#"<row r="{number}">{cells}</row>"#)
    };
    let cases = [
        (
            "emphasis, links and escapes",
            r#"<fonts><font><sz val="11"/></font><font><b/></font><font><i val="1"/><b val="0"/></font></fonts><dxfs><dxf><font><b/></font></dxf></dxfs><cellXfs><xf numFmtId="0" fontId="0"/><xf numFmtId="0" fontId="1"/><xf numFmtId="0" fontId="2"/></cellXfs>"#,
            r#"<sheetData>
              <row r="1"><c r="A1" t="inlineStr" s="1"><is><t>Codes by year</t></is></c></row>
              <row r="2"><c r="A2" t="inlineStr"><is><t># of codes</t></is></c></row>
              <row r="3"><c r="A3" t="inlineStr" s="1"><is><t>Code</t></is></c><c r="B3" t="inlineStr" s="1"><is><t>Source</t></is></c></row>
              <row r="4"><c r="A4" t="inlineStr"><is><t>A04</t></is></c><c r="B4" t="inlineStr"><is><t>CDC</t></is></c></row>
              <row r="5"><c r="A5" t="inlineStr" s="2"><is><t>B10</t></is></c><c r="B5" t="inlineStr"><is><t>FDA</t></is></c></row>
              <row r="6"><c r="A6" t="inlineStr"><is><t>C20</t></is></c><c r="B6" t="inlineStr"><is><t>NIH</t></is></c></row>
              <row r="7"><c r="A7" t="inlineStr"><is><t>D30</t></is></c><c r="B7" t="inlineStr"><is><t>USDA</t></is></c></row>
            </sheetData>
            <hyperlinks><hyperlink ref="B4" r:id="rIdCdc" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><hyperlink ref="B6" r:id="rIdBad" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></hyperlinks>"#.to_owned(),
            vec![(
                "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
                relationships(&format!(
                    r#"<Relationship Id="rIdCdc" Type="{RELATIONSHIPS}/hyperlink" Target="https://www.cdc.gov/a b" TargetMode="External"/><Relationship Id="rIdBad" Type="{RELATIONSHIPS}/hyperlink" Target="javascript:alert(1)" TargetMode="External"/>"#
                )),
            )],
            "**Codes by year**\n\n\\# of codes\n\n| **Code** | **Source** |\n| --- | --- |\n| A04 | [CDC](https://www.cdc.gov/a%20b) |\n| *B10* | FDA |\n| C20 | NIH |\n| D30 | USDA |",
        ),
        (
            "bold numbers are not emphasised",
            r#"<fonts><font/><font><b/></font></fonts><cellXfs><xf fontId="0"/><xf fontId="1"/></cellXfs>"#,
            format!("<sheetData>{}{}</sheetData>", bold(1), bold(2)),
            vec![],
            "| 1 | 2 |\n| --- | --- |\n| 2 | 2 |",
        ),
        (
            "text drawn in its background color stays hidden",
            r#"<fonts><font/><font><color theme="0"/></font><font><color theme="9" tint="0.5"/></font></fonts><fills><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor theme="9" tint="0.5"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FF1F3864"/></patternFill></fill></fills><cellXfs><xf fontId="0" fillId="0"/><xf fontId="1" fillId="0"/><xf fontId="2" fillId="2"/><xf fontId="1" fillId="3"/></cellXfs>"#,
            format!(
                r#"<sheetData>{}{}{}{}</sheetData><tableParts count="1"><tablePart r:id="rIdTable" xmlns:r="{RELATIONSHIPS}"/></tableParts>"#,
                row(1, &[(0, "Codebook"), (1, "blank")]),
                row(2, &[(1, "Field"), (1, "Value")]),
                row(3, &[(0, "Age"), (2, "blank")]),
                row(4, &[(0, "Sex"), (3, "Shown")]),
            ),
            vec![
                (
                    "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
                    relationships(&format!(r#"<Relationship Id="rIdTable" Type="{RELATIONSHIPS}/table" Target="../tables/table1.xml"/>"#)),
                ),
                (
                    "xl/tables/table1.xml".to_owned(),
                    format!(r#"<table xmlns="{MAIN}" id="1" name="Codes" ref="A2:B4"/>"#),
                ),
            ],
            "Codebook\n\n| Field | Value |\n| --- | --- |\n| Age |  |\n| Sex | Shown |",
        ),
        (
            "indented and bulleted rows become lists and labels stay out of headers",
            r#"<cellXfs><xf numFmtId="0"/><xf numFmtId="0" applyAlignment="1"><alignment indent="2"/></xf></cellXfs>"#,
            format!(
                r#"<sheetData>{}{}{}{}<row r="5">{}<c r="B5"><v>0</v></c></row>{}{}</sheetData>"#,
                row(1, &[(0, "What to report")]),
                row(2, &[(1, "Job title")]),
                row(3, &[(0, "• Wage rate")]),
                row(4, &[(0, "Then fill in the table.")]),
                text_cell("A5", 0, "Total ="),
                row(6, &[(0, "Job"), (0, "Wage")]),
                row(7, &[(0, "Clerk"), (0, "$12")]),
            ),
            vec![],
            "What to report\n\n- Job title\n- Wage rate\n\nThen fill in the table.\n\nTotal = 0\n\n| Job | Wage |\n| --- | --- |\n| Clerk | $12 |",
        ),
    ];
    for (name, style_sheet, xml, extra_parts, expected) in cases {
        let mut parts = styled_parts(sheet("Sheet", &xml), style_sheet);
        parts.extend(extra_parts);
        assert_eq!(markdown(&package(&parts)), [expected], "{name}");
    }
}

#[test]
fn drawings_and_chart_sheets_add_their_text() {
    const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
    let mut parts = workbook_parts(
        &[sheet(
            "Data",
            r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Year</t></is></c><c r="B1" t="inlineStr"><is><t>Value</t></is></c></row></sheetData><drawing r:id="rIdDrawing" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/>"#,
        )],
        &[],
        &[],
        "",
    );
    let anchor = |row: u32, body: &str| {
        format!(
            "<xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:row>{row}</xdr:row></xdr:from>{body}</xdr:twoCellAnchor>"
        )
    };
    let draft = r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="2" name="WordArt"/></xdr:nvSpPr><xdr:txBody><a:p><a:r><a:t>Dr</a:t></a:r><a:r><a:t>aft</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#;
    let chart_link = relationships(&format!(
        r#"<Relationship Id="rIdChart" Type="{RELATIONSHIPS}/chart" Target="../charts/chart1.xml"/>"#
    ));
    parts.extend([
        (
            "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
            relationships(&format!(r#"<Relationship Id="rIdDrawing" Type="{RELATIONSHIPS}/drawing" Target="../drawings/drawing1.xml"/>"#)),
        ),
        (
            "xl/drawings/drawing1.xml".to_owned(),
            format!(
                r#"<xdr:wsDr xmlns:xdr="{DRAWING}" xmlns:a="a" xmlns:c="c" xmlns:r="{RELATIONSHIPS}">{}{}{}{}</xdr:wsDr>"#,
                anchor(9, r#"<xdr:graphicFrame><a:graphic><a:graphicData><c:chart r:id="rIdChart"/></a:graphicData></a:graphic></xdr:graphicFrame>"#),
                anchor(5, draft),
                anchor(1, draft),
                anchor(3, r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="4" name="Picture 3" descr="Agency logo"/></xdr:nvPicPr></xdr:pic>"#),
            ),
        ),
        ("xl/drawings/_rels/drawing1.xml.rels".to_owned(), chart_link.clone()),
        (
            "xl/charts/chart1.xml".to_owned(),
            r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Values by </a:t></a:r><a:r><a:t>year</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:lineChart>
              <c:ser><c:tx><c:strRef><c:f>Data!$B$1</c:f><c:strCache><c:pt idx="0"><c:v>Value</c:v></c:pt></c:strCache></c:strRef></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>7</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
              <c:ser><c:tx><c:v>Value</c:v></c:tx></c:ser>
              </c:lineChart><c:catAx><c:delete val="0"/><c:axPos val="b"/><c:title><c:tx><c:rich><a:p><a:r><a:t>Year</a:t></a:r></a:p></c:rich></c:tx></c:title></c:catAx><c:valAx><c:delete val="1"/><c:axPos val="l"/><c:title><c:tx><c:rich><a:p><a:r><a:t>Hidden</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx></c:plotArea></c:chart></c:chartSpace>"#.to_owned(),
        ),
    ]);
    assert_eq!(
        markdown(&package(&parts)),
        [
            "| Year | Value |\n| --- | --- |\n\nDraft\n\nAgency logo\n\n**Values by year**\n\n- Horizontal axis: Year\n- Series: Value"
        ]
    );

    for (path, xml) in &mut parts {
        if path == "xl/workbook.xml" {
            *xml = xml.replace(
                "</sheets>",
                r#"<sheet name="Plot" sheetId="9" r:id="rIdPlot"/></sheets>"#,
            );
        }
        if path == "xl/_rels/workbook.xml.rels" {
            *xml = xml.replace(
                "</Relationships>",
                &format!(r#"<Relationship Id="rIdPlot" Type="{RELATIONSHIPS}/chartsheet" Target="chartsheets/sheet1.xml"/></Relationships>"#),
            );
        }
    }
    parts.extend([
        (
            "xl/chartsheets/sheet1.xml".to_owned(),
            format!(r#"<chartsheet xmlns="{MAIN}" xmlns:r="{RELATIONSHIPS}"><drawing r:id="rId1"/></chartsheet>"#),
        ),
        (
            "xl/chartsheets/_rels/sheet1.xml.rels".to_owned(),
            relationships(&format!(r#"<Relationship Id="rId1" Type="{RELATIONSHIPS}/drawing" Target="../drawings/drawing2.xml"/>"#)),
        ),
        (
            "xl/drawings/drawing2.xml".to_owned(),
            format!(r#"<xdr:wsDr xmlns:xdr="{DRAWING}" xmlns:a="a" xmlns:c="c" xmlns:r="{RELATIONSHIPS}"><xdr:absoluteAnchor><xdr:graphicFrame><a:graphic><a:graphicData><c:chart r:id="rIdChart"/></a:graphicData></a:graphic></xdr:graphicFrame></xdr:absoluteAnchor></xdr:wsDr>"#),
        ),
        ("xl/drawings/_rels/drawing2.xml.rels".to_owned(), chart_link),
    ]);
    let pages = markdown(&package(&parts));
    assert_eq!(pages.len(), 2);
    assert_eq!(
        pages[1],
        "# Plot\n\n**Values by year**\n\n- Horizontal axis: Year\n- Series: Value"
    );
}
