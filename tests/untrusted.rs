//! Hostile documents from fuzzing and hand-built bombs. Each must fail fast or convert to
//! Markdown no larger than a small multiple of its input.

use std::io::{Cursor, Write};

use parser::{ExtractError, ExtractOptions, Format, extract};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A ZIP with every part deflated except a leading `mimetype`, as OpenDocument requires.
fn zip(parts: &[(&str, String)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in parts {
        let method = if *name == "mimetype" {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        zip.start_file(*name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn markdown(bytes: &[u8], format: Option<Format>) -> Result<String, ExtractError> {
    let options = ExtractOptions {
        format,
        ..ExtractOptions::default()
    };
    let document = extract(bytes, options)?;
    Ok(document
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect::<Vec<_>>()
        .join("\n\n"))
}

fn markdown_bytes(bytes: &[u8], format: Option<Format>) -> Result<usize, ExtractError> {
    markdown(bytes, format).map(|markdown| markdown.len())
}

/// A one-page PDF with `page` added to the page dictionary and `content` as its content stream.
fn pdf(page: &str, content: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R {page} >>"),
        format!("{content}\nendstream"),
    ];
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        write!(pdf, "{} 0 obj\n{object}\nendobj\n", index + 1).unwrap();
    }
    let xref = pdf.len();
    write!(pdf, "xref\n0 5\n0000000000 65535 f \n").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        pdf,
        "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    pdf
}

fn stream(data: &str) -> String {
    format!("<< /Length {} >>\nstream\n{data}", data.len())
}

#[test]
fn pdf_nesting_too_deep_to_parse_is_rejected() {
    let text = stream("BT /F1 12 Tf 72 700 Td (Hello) Tj ET");
    let nested = format!("/Nested {}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(
        extract(&pdf(&nested, &text), ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );

    let operands = format!(
        "/P {}{} BDC EMC",
        "<< /A ".repeat(100_000),
        ">>".repeat(100_000)
    );
    assert_eq!(
        extract(&pdf("", &stream(&operands)), ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );
}

#[test]
fn bytes_without_the_pdf_signature_are_not_rebuilt_as_a_pdf() {
    let mut objects: Vec<u8> = (1..=8)
        .flat_map(|number| format!("{number} 0 obj\n<< /A 1 >>\n").into_bytes())
        .collect();
    objects.extend(format!("{}\n", "x".repeat(63)).repeat(4000).into_bytes());
    assert_eq!(
        extract(&objects, ExtractOptions::default()),
        Err(ExtractError::InvalidPdf)
    );
    let mut late = vec![b' '; 1024];
    late.extend(pdf("", &stream("BT /F1 12 Tf 72 700 Td (Hello) Tj ET")));
    assert_eq!(
        extract(&late, ExtractOptions::default()),
        Err(ExtractError::InvalidPdf)
    );
}

#[test]
fn csv_rows_shorter_than_the_widest_are_not_padded() {
    let mut csv = b"h\n".to_vec();
    csv.extend(b"x,".repeat(100_000));
    csv.extend(b"\n");
    csv.extend(b"a\n".repeat(998));
    let size = markdown_bytes(&csv, Some(Format::Csv)).unwrap();
    assert!(size < 10 * csv.len(), "{size} bytes from {}", csv.len());
}

#[test]
fn csv_header_repeated_on_every_page_is_bounded() {
    let mut csv = b"x,".repeat(100_000);
    csv.extend(b"\n");
    csv.extend(b"a\n".repeat(100_000));
    assert_eq!(
        markdown_bytes(&csv, Some(Format::Csv)),
        Err(ExtractError::TooLarge)
    );
}

const ODF: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0""#;

fn odf(kind: &str, body: &str) -> Vec<u8> {
    zip(&[
        (
            "mimetype",
            format!("application/vnd.oasis.opendocument.{kind}"),
        ),
        (
            "content.xml",
            format!(
                "<office:document-content {ODF}><office:body><office:{kind}>{body}</office:{kind}></office:body></office:document-content>"
            ),
        ),
    ])
}

fn text_cell(columns: usize, text: &str) -> String {
    format!(
        r#"<table:table-cell table:number-columns-repeated="{columns}"><text:p>{text}</text:p></table:table-cell>"#
    )
}

#[test]
fn repeated_spreadsheet_rows_count_their_text() {
    let row = format!(
        r#"<table:table-row table:number-rows-repeated="1000">{}</table:table-row>"#,
        text_cell(2000, &"q".repeat(2000))
    );
    let sheet = odf(
        "spreadsheet",
        &format!(r#"<table:table table:name="S">{row}</table:table>"#),
    );
    assert_eq!(markdown_bytes(&sheet, None), Err(ExtractError::TooLarge));
}

#[test]
fn hidden_columns_are_found_without_scanning_every_range() {
    let columns = r#"<table:table-column table:visibility="collapse"/><table:table-column/>"#;
    let row = format!(
        "<table:table-row>{}</table:table-row>",
        text_cell(16_384, "x")
    );
    let sheet = odf(
        "spreadsheet",
        &format!(
            r#"<table:table table:name="S">{}{}</table:table>"#,
            columns.repeat(8192),
            row.repeat(60)
        ),
    );
    let markdown = markdown(&sheet, None).unwrap();
    let lines: Vec<&str> = markdown.lines().collect();
    assert_eq!(lines.len(), 63);
    assert_eq!(lines[2], format!("|{}", " x |".repeat(8192)));
}

#[test]
fn repeated_text_table_cells_count_their_text() {
    let row = format!(
        r#"<table:table-row table:number-rows-repeated="1024">{}</table:table-row>"#,
        text_cell(1024, &"q".repeat(1000))
    );
    let document = odf("text", &format!("<table:table>{row}</table:table>"));
    assert_eq!(markdown_bytes(&document, None), Err(ExtractError::TooLarge));
}

#[test]
fn covered_text_table_cells_count_against_the_cell_budget_as_they_are_read() {
    let covered = r#"<table:covered-table-cell table:number-columns-repeated="1024"/>"#;
    let unfinished = zip(&[
        (
            "mimetype",
            "application/vnd.oasis.opendocument.text".to_owned(),
        ),
        (
            "content.xml",
            format!(
                "<office:document-content {ODF}><office:body><office:text><table:table><table:table-row>{}",
                covered.repeat(10_000)
            ),
        ),
    ]);
    assert_eq!(
        markdown_bytes(&unfinished, None),
        Err(ExtractError::TooLarge)
    );
}

#[test]
fn text_tables_count_the_cells_their_layout_fills_in() {
    let wide = format!(
        "<table:table-row>{}</table:table-row>",
        "<table:table-cell/>".repeat(50_000)
    );
    let short = "<table:table-row><table:table-cell><text:p>a</text:p></table:table-cell></table:table-row>";
    let document = odf(
        "text",
        &format!("<table:table>{wide}{}</table:table>", short.repeat(5000)),
    );
    assert_eq!(markdown_bytes(&document, None), Err(ExtractError::TooLarge));
}

const PRESENTATION: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A one-slide deck whose slide holds `frame`, a graphic frame, which may refer to `graphic`,
/// a chart or diagram part, as `rId2`.
fn deck(frame: &str, graphic: Option<String>) -> Vec<u8> {
    let mut parts = vec![
        (
            "[Content_Types].xml",
            r#"<Types><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>"#.to_owned(),
        ),
        (
            "ppt/presentation.xml",
            format!(r#"<p:presentation {PRESENTATION}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#),
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            format!(r#"<Relationships><Relationship Id="rId1" Type="{RELATIONSHIPS}/slide" Target="slides/slide1.xml"/></Relationships>"#),
        ),
        (
            "ppt/slides/slide1.xml",
            format!(r#"<p:sld {PRESENTATION}><p:cSld><p:spTree><p:graphicFrame><a:graphic><a:graphicData>{frame}</a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#),
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            format!(r#"<Relationships><Relationship Id="rId2" Type="{RELATIONSHIPS}/chart" Target="../graphics/graphic.xml"/></Relationships>"#),
        ),
    ];
    if let Some(graphic) = graphic {
        parts.push(("ppt/graphics/graphic.xml", graphic));
    }
    zip(&parts)
}

fn chart(series: &str) -> Vec<u8> {
    deck(
        r#"<c:chart xmlns:c="c" r:id="rId2"/>"#,
        Some(format!(
            r#"<c:chartSpace xmlns:c="c"><c:chart><c:plotArea><c:barChart>{series}</c:barChart></c:plotArea></c:chart></c:chartSpace>"#
        )),
    )
}

#[test]
fn chart_points_are_indexed_rather_than_searched() {
    let points: String = (0..50_000)
        .map(|index| format!(r#"<c:pt idx="{index}"><c:v>1</c:v></c:pt>"#))
        .collect();
    let deck = chart(&format!(
        "<c:ser><c:val><c:numRef><c:numCache>{points}</c:numCache></c:numRef></c:val></c:ser>"
    ));
    let markdown = markdown(&deck, None).unwrap();
    assert_eq!(markdown.lines().count(), 50_002);
    assert!(
        markdown.ends_with("\n|  | 1 |"),
        "{}",
        &markdown[markdown.len() - 40..]
    );
}

#[test]
fn chart_tables_with_sparse_series_are_dropped() {
    let series: String = (0..12_000)
        .map(|index| {
            format!(r#"<c:ser><c:val><c:pt idx="{index}"><c:v>1</c:v></c:pt></c:val></c:ser>"#)
        })
        .collect();
    assert_eq!(markdown_bytes(&chart(&series), None), Ok(0));
}

#[test]
fn slide_table_rows_shorter_than_the_widest_are_not_padded() {
    let cell = "<a:tc><a:txBody><a:p><a:r><a:t>x</a:t></a:r></a:p></a:txBody></a:tc>";
    let table = format!(
        "<a:tbl><a:tr>{}</a:tr>{}</a:tbl>",
        cell.repeat(3000),
        format!("<a:tr>{cell}</a:tr>").repeat(3000)
    );
    let size = markdown_bytes(&deck(&table, None), None).unwrap();
    assert!(size < 100_000, "{size} bytes");
}

#[test]
fn diagram_nodes_are_listed_once_however_often_they_are_linked() {
    let points = format!(
        r#"<dgm:pt modelId="0" type="doc"><dgm:t/></dgm:pt>{}"#,
        r#"<dgm:pt modelId="1"><dgm:t><a:p><a:r><a:t>x</a:t></a:r></a:p></dgm:t></dgm:pt>"#
            .repeat(1000)
    );
    let links = format!(
        r#"<dgm:cxn srcId="0" destId="1"/>{}"#,
        r#"<dgm:cxn srcId="1" destId="1"/>"#.repeat(20_000)
    );
    let data = format!(
        r#"<dgm:dataModel xmlns:dgm="d" xmlns:a="a"><dgm:ptLst>{points}</dgm:ptLst><dgm:cxnLst>{links}</dgm:cxnLst></dgm:dataModel>"#
    );
    let deck = deck(r#"<dgm:relIds xmlns:dgm="d" r:dm="rId2"/>"#, Some(data));
    assert_eq!(markdown(&deck, None).unwrap(), "- x");
}
