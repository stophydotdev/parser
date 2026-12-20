use std::io::{Cursor, Write};

use stophy_parser::{Format, ParseError, ParseOptions, parse};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const NAMESPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0" office:version="1.3""#;
const TEXT: &str = "application/vnd.oasis.opendocument.text";
const SPREADSHEET: &str = "application/vnd.oasis.opendocument.spreadsheet";
const PRESENTATION: &str = "application/vnd.oasis.opendocument.presentation";

/// A package with `mimetype` first and stored, as the format requires.
fn package(mimetype: &str, parts: &[(&str, String)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(mimetype.as_bytes()).unwrap();
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (path, content) in parts {
        zip.start_file(*path, deflated).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn content(kind: &str, styles: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {NAMESPACES}><office:automatic-styles>{styles}</office:automatic-styles><office:body><office:{kind}>{body}</office:{kind}></office:body></office:document-content>"#
    )
}

fn flat(mimetype: &str, kind: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document {NAMESPACES} office:mimetype="{mimetype}"><office:body><office:{kind}>{body}</office:{kind}></office:body></office:document>"#
    )
}

fn common_styles(styles: &str) -> String {
    format!(
        r#"<office:document-styles {NAMESPACES}><office:styles>{styles}</office:styles></office:document-styles>"#
    )
}

fn odt(styles: &str, common: &str, body: &str) -> Vec<u8> {
    package(
        TEXT,
        &[
            ("styles.xml", common_styles(common)),
            ("content.xml", content("text", styles, body)),
        ],
    )
}

fn markdown(bytes: &[u8]) -> Vec<String> {
    parse(bytes, ParseOptions::default())
        .unwrap()
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

fn page_numbers(bytes: &[u8], pages: std::ops::RangeInclusive<usize>) -> Vec<usize> {
    let options = ParseOptions {
        pages: Some(pages),
        ..ParseOptions::default()
    };
    let document = parse(bytes, options).unwrap();
    document.pages.iter().map(|page| page.number).collect()
}

#[test]
fn detects_packages_templates_and_flat_documents() {
    let body = "<text:p>Hello</text:p>";
    assert_eq!(Format::detect(&odt("", "", body)), Some(Format::Odt));
    let template = package(
        "application/vnd.oasis.opendocument.spreadsheet-template",
        &[("content.xml", content("spreadsheet", "", ""))],
    );
    assert_eq!(Format::detect(&template), Some(Format::Ods));

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("content.xml", options).unwrap();
    zip.write_all(content("presentation", "", "").as_bytes())
        .unwrap();
    zip.start_file("META-INF/manifest.xml", options).unwrap();
    zip.write_all(br#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.presentation"/></manifest:manifest>"#).unwrap();
    let unordered = zip.finish().unwrap().into_inner();
    assert_eq!(Format::detect(&unordered), Some(Format::Odp));

    let flat = flat(TEXT, "text", body);
    assert_eq!(Format::detect(flat.as_bytes()), Some(Format::Odt));
    assert_eq!(markdown(flat.as_bytes()), ["Hello"]);

    let drawing = package("application/vnd.oasis.opendocument.graphics", &[]);
    assert_eq!(Format::detect(&drawing), Some(Format::Zip));
    assert!(!matches!(
        Format::detect(b"<?xml version=\"1.0\"?><html/>"),
        Some(Format::Odt | Format::Ods | Format::Odp)
    ));
}

#[test]
fn text_documents_convert_to_markdown() {
    let item = |text: &str| format!("<text:list-item><text:p>{text}</text:p></text:list-item>");
    let cell = |text: &str| format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>");
    let form_row = |label: &str| {
        format!(
            "<table:table-row><table:table-cell><text:p>{label}</text:p></table:table-cell><table:table-cell><text:p/></table:table-cell></table:table-row>"
        )
    };
    let cases: [(&str, &str, &str, String, &[&str]); 8] = [
        (
            "headings, emphasis, links and line breaks",
            r#"<style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style><style:style style:name="T2" style:family="text"><style:text-properties fo:font-style="italic"/></style:style><style:style style:name="P1" style:family="paragraph" style:parent-style-name="Title"/>"#,
            r#"<style:style style:name="Title" style:family="paragraph"><style:text-properties fo:font-weight="bold"/></style:style>"#,
            r##"<text:p text:style-name="P1">Annual   report</text:p><text:h text:outline-level="2">Scope <text:span text:style-name="T1">and</text:span> aims</text:h><text:p>A <text:span text:style-name="T1">bold <text:span text:style-name="T2">mixed</text:span></text:span> claim, see <text:a xlink:href="https://example.org/a b">the <text:span text:style-name="T2">site</text:span></text:a> or <text:a xlink:href="#Intro">the intro</text:a>.<text:line-break/>Next<text:tab/>line<text:s text:c="3"/>here</text:p><text:p/>"##.to_owned(),
            &[
                "# Annual report\n\n## Scope and aims\n\nA **bold *mixed*** claim, see [the *site*](https://example.org/a%20b) or the intro.\nNext line here",
            ],
        ),
        (
            "lists are numbered like the office suite",
            r#"<text:list-style style:name="N"><text:list-level-style-number text:level="1" style:num-suffix="." style:num-format="1"/><text:list-level-style-number text:level="2" style:num-prefix="(" style:num-suffix=")" style:num-format="a"/></text:list-style><text:list-style style:name="B"><text:list-level-style-bullet text:level="1" text:bullet-char="•"/><text:list-level-style-bullet text:level="2" text:bullet-char="◦"/></text:list-style><text:list-style style:name="Outline"><text:list-level-style-number text:level="1" style:num-format="1"/><text:list-level-style-number text:level="2" style:num-format="1" style:num-suffix="." text:display-levels="2"/></text:list-style>"#,
            "",
            format!(
                r#"<text:list text:style-name="N">{}<text:list-item><text:p>Second</text:p><text:p>more of second</text:p><text:list>{}{}</text:list></text:list-item></text:list><text:p>Between</text:p><text:list text:style-name="N" text:continue-numbering="true">{}</text:list><text:list text:style-name="B">{}<text:list-item><text:list>{}</text:list></text:list-item><text:list-header><text:p>Unmarked note</text:p></text:list-header></text:list><text:list text:style-name="Outline"><text:list-item><text:p>Top</text:p><text:list>{}{}</text:list></text:list-item></text:list><text:list text:style-name="N"><text:list-item text:start-value="7"><text:p>Seventh</text:p></text:list-item></text:list>"#,
                item("First"),
                item("Sub one"),
                item("Sub two"),
                item("Third"),
                item("Dot"),
                item("Nested dot"),
                item("Child"),
                item("Child again"),
            ),
            &[
                "1. First\n2. Second\n   more of second\n   - (a) Sub one\n   - (b) Sub two\n\nBetween\n\n3. Third\n- Dot\n  - Nested dot\n\nUnmarked note\n\n- 1 Top\n  - 1.1. Child\n  - 1.2. Child again\n7. Seventh",
            ],
        ),
        (
            "headings are numbered from the outline style",
            r#"<style:style style:name="P1" style:family="paragraph"><style:paragraph-properties/></style:style><style:style style:name="P2" style:family="paragraph" style:list-style-name="Other"/>"#,
            r#"<text:outline-style style:name="Outline"><text:outline-level-style text:level="1" style:num-format="1" style:num-suffix="."/><text:outline-level-style text:level="2" style:num-format="1" text:display-levels="2"/></text:outline-style><text:list-style style:name="Other"><text:list-level-style-number text:level="1" style:num-format="1"/></text:list-style>"#,
            r#"<text:h text:outline-level="1">Intro</text:h><text:h text:outline-level="2">Scope</text:h><text:h text:outline-level="2">Terms</text:h><text:h text:outline-level="1">Method</text:h><text:h text:outline-level="2">Data</text:h><text:h text:style-name="P2" text:outline-level="2">Unnumbered</text:h><text:h text:outline-level="1" text:is-list-header="true">Annex</text:h>"#.to_owned(),
            &[
                "# 1. Intro\n\n## 1.1 Scope\n\n## 1.2 Terms\n\n# 2. Method\n\n## 2.1 Data\n\n## Unnumbered\n\n# Annex",
            ],
        ),
        (
            "tables with spans, repeats and box tables",
            "",
            "",
            format!(
                r#"<table:table><table:table-columns><table:table-column table:number-columns-repeated="3"/></table:table-columns><table:table-header-rows><table:table-row>{}{}{}</table:table-row></table:table-header-rows><table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>Wide | cell</text:p><text:p>second line</text:p></table:table-cell><table:covered-table-cell/>{}</table:table-row><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"><text:p>x</text:p></table:table-cell><table:table-cell><text:list><text:list-item><text:p>a</text:p></text:list-item><text:list-item><text:p>b</text:p></text:list-item></text:list></table:table-cell></table:table-row><table:table-row><table:table-cell/><table:table-cell/><table:table-cell/></table:table-row></table:table><table:table><table:table-row>{}</table:table-row><table:table-row><table:table-cell><text:h text:outline-level="3">Boxed heading</text:h></table:table-cell></table:table-row></table:table>"#,
                cell("Name"),
                cell("Kind"),
                cell("Notes"),
                cell("n"),
                cell("Note in a box"),
            ),
            &[
                "| Name | Kind | Notes |\n| --- | --- | --- |\n| Wide \\| cell second line |  | n |\n| x | x | - a - b |\n| x | x | - a - b |\n\nNote in a box\n\n### Boxed heading",
            ],
        ),
        (
            "footnotes on their page and endnotes at the end",
            r#"<style:style style:name="Break" style:family="paragraph"><style:paragraph-properties fo:break-before="page"/></style:style>"#,
            "",
            r#"<text:p>Claim<text:note text:note-class="footnote"><text:note-citation>1</text:note-citation><text:note-body><text:p>Source <text:span>one</text:span>.</text:p><text:p>More.</text:p></text:note-body></text:note> and<text:note text:note-class="endnote"><text:note-citation>i</text:note-citation><text:note-body><text:p>Late note.</text:p></text:note-body></text:note>.</text:p><text:p text:style-name="Break">Second page<text:note text:note-class="footnote"><text:note-citation>2</text:note-citation><text:note-body><text:p>Two.</text:p></text:note-body></text:note></text:p>"#.to_owned(),
            &[
                "Claim[^1] and[^i].\n\n[^1]: Source one. More.",
                "Second page[^2]\n\n[^2]: Two.\n\n[^i]: Late note.",
            ],
        ),
        (
            "images are described and text boxes follow their anchor",
            "",
            "",
            r#"<text:p>Before <draw:frame draw:name="Picture 1"><draw:image xlink:href="Pictures/a.png"><text:p/></draw:image><svg:title>Logo</svg:title><svg:desc>Crest of the   agency</svg:desc></draw:frame>after.</text:p><text:p><draw:frame><draw:image xlink:href="Pictures/b.png"/></draw:frame><draw:frame><draw:text-box><text:p>Boxed caption</text:p></draw:text-box></draw:frame></text:p>"#.to_owned(),
            &["Before after.\n\n![Crest of the agency]()\n\nBoxed caption"],
        ),
        (
            "comments, tracked changes and hidden text are left out",
            r#"<style:style style:name="Hidden" style:family="text"><style:text-properties text:display="none"/></style:style>"#,
            "",
            r##"<text:tracked-changes><text:changed-region><text:deletion><text:p>Deleted</text:p></text:deletion></text:changed-region></text:tracked-changes><text:sequence-decls><text:sequence-decl text:name="Figure"/></text:sequence-decls><text:p>Kept<office:annotation><dc:creator xmlns:dc="http://purl.org/dc/elements/1.1/">A</dc:creator><text:p>Comment</text:p></office:annotation><text:span text:style-name="Hidden"> secret</text:span> text <text:page-number>3</text:page-number></text:p><text:section text:name="S" text:display="none"><text:p>Hidden section</text:p></text:section><text:table-of-content><text:table-of-content-source><text:index-title-template>Contents</text:index-title-template></text:table-of-content-source><text:index-body><text:index-title><text:p>Contents</text:p></text:index-title><text:p><text:a xlink:href="#Intro">Intro<text:tab/>1</text:a></text:p></text:index-body></text:table-of-content>"##.to_owned(),
            &["Kept text\n\nContents\n\n- Intro 1"],
        ),
        (
            "form tables with empty fields stay tables",
            "",
            "",
            format!(
                "<table:table>{}{}</table:table><table:table><table:table-row><table:table-cell><text:p>{}</text:p></table:table-cell><table:table-cell/></table:table-row></table:table>",
                form_row("First name"),
                form_row("Last name"),
                "A long introduction set beside a picture. ".repeat(3)
            ),
            &[
                "| First name |  |\n| --- | --- |\n| Last name |  |\n\nA long introduction set beside a picture. A long introduction set beside a picture. A long introduction set beside a picture.",
            ],
        ),
    ];
    for (name, styles, common, body, expected) in cases {
        assert_eq!(markdown(&odt(styles, common, &body)), expected, "{name}");
    }
}

#[test]
fn splits_pages_at_explicit_breaks_only() {
    let styles = r#"<style:style style:name="Before" style:family="paragraph"><style:paragraph-properties fo:break-before="page"/></style:style><style:style style:name="After" style:family="paragraph"><style:paragraph-properties fo:break-after="page"/></style:style><style:style style:name="Master" style:family="paragraph" style:master-page-name="Landscape"/><style:style style:name="Wide" style:family="table"><style:table-properties fo:break-before="page"/></style:style>"#;
    let body = r#"<text:p text:style-name="Master">First</text:p><text:p>Still first<text:soft-page-break/> page</text:p><text:p text:style-name="After">Last on one</text:p><text:p>Two</text:p><text:p text:style-name="Before">Three</text:p><text:list><text:list-item><text:p>Item</text:p></text:list-item><text:list-item><text:p text:style-name="Master">Item on four</text:p></text:list-item></text:list><table:table table:style-name="Wide"><table:table-row><table:table-cell><text:p>Five</text:p></table:table-cell></table:table-row></table:table>"#;
    let document = odt(styles, "", body);
    assert_eq!(
        markdown(&document),
        [
            "First\n\nStill first page\n\nLast on one",
            "Two",
            "Three\n\n- Item",
            "- Item on four",
            "Five"
        ]
    );
    let range = parse(
        &document,
        ParseOptions {
            pages: Some(2..=3),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(range.total_pages, 5);
    assert_eq!(page_numbers(&document, 2..=3), [2, 3]);
    assert_eq!(page_numbers(&document, 4..=6), [4, 5]);
    assert_eq!(
        parse(
            &document,
            ParseOptions {
                pages: Some(6..=7),
                ..ParseOptions::default()
            }
        ),
        Err(ParseError::PageOutOfRange {
            page: 6,
            total_pages: 5
        })
    );
}

fn ods(styles: &str, tables: &str) -> Vec<u8> {
    package(
        SPREADSHEET,
        &[("content.xml", content("spreadsheet", styles, tables))],
    )
}

fn row(cells: &[&str]) -> String {
    let cells: String = cells
        .iter()
        .map(|text| {
            if text.is_empty() {
                "<table:table-cell/>".to_owned()
            } else {
                format!(r#"<table:table-cell office:value-type="string"><text:p>{text}</text:p></table:table-cell>"#)
            }
        })
        .collect();
    format!("<table:table-row>{cells}</table:table-row>")
}

#[test]
fn converts_visible_sheets_with_titles_tables_and_notes() {
    let styles = r#"<style:style style:name="ta-hidden" style:family="table"><style:table-properties table:display="false"/></style:style>"#;
    let sales = format!(
        r#"<table:table table:name="Sales &amp; Costs"><table:table-column/><table:table-column table:visibility="collapse"/><table:table-column table:number-columns-repeated="16382"/>{}{}{}<table:table-row><table:table-cell office:value-type="string"><text:p>North</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="5"><text:p>5</text:p></table:table-cell><table:table-cell office:value-type="currency" office:currency="GBP" office:value="1234.5"><text:p>£1,234.50</text:p></table:table-cell><table:table-cell table:number-columns-repeated="16381"/></table:table-row><table:table-row table:visibility="collapse">{}</table:table-row><table:table-row table:number-rows-repeated="2"><table:table-cell office:value-type="string"><text:p>Same</text:p></table:table-cell><table:table-cell/><table:table-cell office:value-type="percentage" office:value="0.256"/><table:table-cell table:number-columns-repeated="16381"/></table:table-row><table:table-row table:number-rows-repeated="1048570"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>{}</table:table>"#,
        row(&["Quarterly sales"]),
        row(&[]),
        row(&["Region", "Secret", "Revenue"]),
        "<table:table-cell><text:p>Hidden row</text:p></table:table-cell>",
        row(&["Source: survey"]),
    );
    let hidden = format!(
        r#"<table:table table:name="Hidden" table:style-name="ta-hidden">{}</table:table>"#,
        row(&["x"])
    );
    let merged = format!(
        r#"<table:table table:name="Merged"><table:table-row><table:table-cell table:number-columns-spanned="2" office:value-type="string"><text:p>Wide</text:p></table:table-cell><table:covered-table-cell office:value-type="string"><text:p>ghost</text:p></table:covered-table-cell><table:table-cell office:value-type="boolean" office:boolean-value="true"/></table:table-row>{}</table:table>"#,
        row(&["a", "b", "c"])
    );
    let document = ods(styles, &format!("{sales}{hidden}{merged}"));
    assert_eq!(Format::detect(&document), Some(Format::Ods));
    assert_eq!(
        markdown(&document),
        [
            "# Sales & Costs\n\nQuarterly sales\n\n| Region | Revenue |\n| --- | --- |\n| North | £1,234.50 |\n| Same | 25.6% |\n| Same | 25.6% |\n\nSource: survey",
            "# Merged\n\n| Wide |  | TRUE |\n| --- | --- | --- |\n| a | b | c |"
        ]
    );
    let range = parse(
        &document,
        ParseOptions {
            pages: Some(2..=2),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(range.total_pages, 2);
    assert_eq!(range.pages[0].number, 2);
}

#[test]
fn renders_stored_values_when_a_cell_has_no_text() {
    let cells = r#"<table:table-row><table:table-cell office:value-type="string"><text:p>Value</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>Kind</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="float" office:value="0.30000000000000004"/><table:table-cell office:value-type="date" office:date-value="2024-03-01T00:00:00"/></table:table-row><table:table-row><table:table-cell office:value-type="time" office:time-value="PT36H05M00S"/><table:table-cell office:value-type="date" office:date-value="2024-03-01T10:30:00"/></table:table-row>"#;
    let document = ods(
        "",
        &format!(r#"<table:table table:name="S">{cells}</table:table>"#),
    );
    assert_eq!(
        markdown(&document),
        [
            "# S\n\n| Value | Kind |\n| --- | --- |\n| 0.3 | 2024-03-01 |\n| 36:05:00 | 2024-03-01 10:30:00 |"
        ]
    );
}

#[test]
fn rejects_malformed_nested_and_oversized_documents() {
    let nested = format!(
        "{}<text:p>deep</text:p>{}",
        "<text:section>".repeat(300),
        "</text:section>".repeat(300)
    );
    let big = r#"<table:table table:name="Big"><table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384"><text:p>x</text:p></table:table-cell></table:table-row></table:table>"#;
    let cases = [
        (
            "unclosed content",
            package(
                TEXT,
                &[(
                    "content.xml",
                    "<office:document-content><office:body><office:text><text:p>open".to_owned(),
                )],
            ),
            ParseError::InvalidOpenDocument,
        ),
        (
            "missing content",
            package(TEXT, &[("styles.xml", common_styles(""))]),
            ParseError::InvalidOpenDocument,
        ),
        (
            "nested sections",
            odt("", "", &nested),
            ParseError::TooLarge,
        ),
        (
            "sheet past the cell limit",
            ods("", big),
            ParseError::TooLarge,
        ),
    ];
    for (name, document, error) in cases {
        assert_eq!(
            parse(&document, ParseOptions::default()),
            Err(error),
            "{name}"
        );
    }
}

#[test]
fn refuses_repeated_cells_whose_text_passes_the_limit() {
    let cell = |repeat: &str, text: &str| {
        format!(r#"<table:table-cell {repeat}><text:p>{text}</text:p></table:table-cell>"#)
    };
    let megabyte = "x".repeat(1 << 20);
    let sheet = ods(
        "",
        &format!(
            r#"<table:table table:name="Big"><table:table-row table:number-rows-repeated="300">{}</table:table-row></table:table>"#,
            cell("", &megabyte)
        ),
    );
    let columns = odt(
        "",
        "",
        &format!(
            "<table:table><table:table-row>{}</table:table-row></table:table>",
            cell(
                r#"table:number-columns-repeated="1000""#,
                &"x".repeat(300 << 10)
            )
        ),
    );
    let inner = format!(
        "<table:table><table:table-row>{}</table:table-row></table:table>",
        cell(
            r#"table:number-columns-repeated="1000""#,
            &"x".repeat(1 << 10)
        )
    );
    let nested = odt(
        "",
        "",
        &format!(
            r#"<table:table><table:table-row table:number-rows-repeated="300"><table:table-cell>{inner}</table:table-cell></table:table-row></table:table>"#
        ),
    );
    for (name, document) in [
        ("repeated rows", sheet),
        ("repeated columns", columns),
        ("nested repeats", nested),
    ] {
        let started = std::time::Instant::now();
        let parsed = parse(&document, ParseOptions::default());
        assert_eq!(parsed.map(|_| ()), Err(ParseError::TooLarge), "{name}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{name}"
        );
    }
}

fn odp(styles: &str, pages: &str) -> Vec<u8> {
    package(
        PRESENTATION,
        &[
            (
                "styles.xml",
                format!(
                    r#"<office:document-styles {NAMESPACES}><office:automatic-styles><style:page-layout style:name="PM1"><style:page-layout-properties fo:page-width="28cm" fo:page-height="15.75cm"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM1"><draw:frame presentation:class="title"><draw:text-box><text:p>Master title</text:p></draw:text-box></draw:frame></style:master-page></office:master-styles><office:styles></office:styles></office:document-styles>"#
                ),
            ),
            ("content.xml", content("presentation", styles, pages)),
        ],
    )
}

fn frame(class: &str, x: f64, y: f64, inner: &str) -> String {
    let class = if class.is_empty() {
        String::new()
    } else {
        format!(r#" presentation:class="{class}""#)
    };
    format!(
        r#"<draw:frame{class} svg:x="{x}cm" svg:y="{y}cm" svg:width="10cm" svg:height="2cm"><draw:text-box>{inner}</draw:text-box></draw:frame>"#
    )
}

#[test]
fn converts_slides_in_order_with_titles_lists_tables_and_notes() {
    let styles = r#"<style:style style:name="dp-hidden" style:family="drawing-page"><style:drawing-page-properties presentation:visibility="hidden"/></style:style><text:list-style style:name="L1"><text:list-level-style-bullet text:level="1" text:bullet-char="●"/><text:list-level-style-bullet text:level="2" text:bullet-char="–"/></text:list-style><text:list-style style:name="L2"><text:list-level-style-number text:level="1" style:num-format=""/></text:list-style><style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>"#;
    let outline = r#"<text:list text:style-name="L1"><text:list-item><text:p>Point <text:span text:style-name="T1">one</text:span></text:p><text:list><text:list-item><text:p>Detail</text:p></text:list-item></text:list></text:list-item></text:list><text:list text:style-name="L2"><text:list-item><text:p>Plain line</text:p></text:list-item></text:list><text:list text:style-name="L1"><text:list-item><text:p>Point two</text:p></text:list-item></text:list>"#;
    let slide = |style: &str, shapes: String| {
        format!(r#"<draw:page draw:master-page-name="Default"{style}>{shapes}</draw:page>"#)
    };
    let first = slide(
        "",
        [
            frame("", 15.0, 10.0, "<text:p>Right column</text:p>"),
            frame("outline", 1.0, 4.0, outline),
            frame("title", 1.0, 1.0, r#"<text:p>Agenda <text:span text:style-name="T1">2026</text:span></text:p>"#),
            frame("", 1.0, 10.0, "<text:p>Left column</text:p>"),
            frame("subtitle", 1.0, 2.5, "<text:p>Kickoff</text:p>"),
            frame("footer", 1.0, 14.0, "<text:p>Footer</text:p>"),
            frame("", 40.0, 1.0, "<text:p>Parked off the slide</text:p>"),
            r#"<draw:frame presentation:class="outline" presentation:placeholder="true"><draw:text-box><text:p>Click to add text</text:p></draw:text-box></draw:frame>"#.to_owned(),
            r#"<presentation:notes><draw:page-thumbnail/><draw:frame presentation:class="notes"><draw:text-box><text:p>Say hello.</text:p></draw:text-box></draw:frame></presentation:notes>"#.to_owned(),
        ]
        .concat(),
    );
    let hidden = slide(
        r#" draw:style-name="dp-hidden""#,
        frame("title", 1.0, 1.0, "<text:p>Hidden</text:p>"),
    );
    let third = slide(
        "",
        [
            r#"<draw:custom-shape draw:name="Title 1" svg:x="1cm" svg:y="1cm" svg:width="20cm" svg:height="2cm"><text:p><text:span text:style-name="T1">Results</text:span></text:p></draw:custom-shape>"#,
            r#"<draw:frame svg:x="1cm" svg:y="4cm" svg:width="20cm" svg:height="5cm"><table:table><table:table-row><table:table-cell><text:p>Year</text:p></table:table-cell><table:table-cell><text:p>Total</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell><text:p>2026</text:p></table:table-cell><table:table-cell><text:p>42</text:p></table:table-cell></table:table-row></table:table></draw:frame>"#,
            r#"<draw:frame svg:x="1cm" svg:y="10cm" svg:width="5cm" svg:height="3cm"><draw:image xlink:href="media/chart.png"/><svg:title/><svg:desc>Bar chart of totals</svg:desc></draw:frame>"#,
        ]
        .concat(),
    );
    let document = odp(styles, &format!("{first}{hidden}{third}"));
    assert_eq!(Format::detect(&document), Some(Format::Odp));
    let parsed = parse(&document, ParseOptions::default()).unwrap();
    assert_eq!(parsed.total_pages, 3);
    assert_eq!(
        parsed
            .pages
            .iter()
            .map(|page| (page.number, page.markdown.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "# Agenda 2026\n\nKickoff\n\n- Point **one**\n  - Detail\n\nPlain line\n\n- Point two\n\nLeft column\n\nRight column\n\n## Notes\n\nSay hello."
            ),
            (
                3,
                "# Results\n\n| Year | Total |\n| --- | --- |\n| 2026 | 42 |\n\n![Bar chart of totals]()"
            )
        ]
    );
}

#[test]
fn reads_flat_spreadsheets_and_presentations() {
    let fods = flat(
        SPREADSHEET,
        "spreadsheet",
        &format!(
            r#"<table:table table:name="Flat">{}{}</table:table>"#,
            row(&["a", "b"]),
            row(&["1", "2"])
        ),
    );
    assert_eq!(Format::detect(fods.as_bytes()), Some(Format::Ods));
    assert_eq!(
        markdown(fods.as_bytes()),
        ["# Flat\n\n| a | b |\n| --- | --- |\n| 1 | 2 |"]
    );
    let fodp = flat(
        PRESENTATION,
        "presentation",
        &format!(
            "<draw:page>{}</draw:page>",
            frame("title", 1.0, 1.0, "<text:p>Flat deck</text:p>")
        ),
    );
    assert_eq!(Format::detect(fodp.as_bytes()), Some(Format::Odp));
    assert_eq!(markdown(fodp.as_bytes()), ["# Flat deck"]);
}

const CHART: &str = r#"<chart:chart xmlns:chart="urn:oasis:names:tc:opendocument:xmlns:chart:1.0"><chart:title><text:p>Revenue by year</text:p></chart:title><chart:legend/><chart:plot-area><chart:axis chart:dimension="y"><chart:title><text:p>Pounds</text:p></chart:title></chart:axis></chart:plot-area><table:table table:name="local-table"><table:table-header-rows><table:table-row><table:table-cell><text:p/></table:table-cell><table:table-cell office:value-type="string"><text:p>Revenue</text:p></table:table-cell></table:table-row></table:table-header-rows><table:table-rows><table:table-row><table:table-cell office:value-type="string"><text:p>2025</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="12"><text:p>12</text:p></table:table-cell></table:table-row></table:table-rows></table:table></chart:chart>"#;

#[test]
fn shows_embedded_charts_as_their_title_and_data() {
    let expected = "# Results\n\n![Revenue chart]()\n\nRevenue by year\n\n|  | Revenue |\n| --- | --- |\n| 2025 | 12 |";
    let slide = format!(
        r#"<draw:page>{}<draw:frame svg:x="1cm" svg:y="4cm" svg:width="20cm" svg:height="9cm"><draw:object xlink:href="./Object 1"/><draw:image xlink:href="./ObjectReplacements/Object 1"/><svg:desc>Revenue chart</svg:desc></draw:frame></draw:page>"#,
        frame("title", 1.0, 1.0, "<text:p>Results</text:p>")
    );
    let packaged = package(
        PRESENTATION,
        &[
            ("content.xml", content("presentation", "", &slide)),
            ("Object 1/content.xml", content("chart", "", CHART)),
        ],
    );
    assert_eq!(markdown(&packaged), [expected]);

    let inline = slide.replace(
        r#"<draw:object xlink:href="./Object 1"/>"#,
        &format!(
            r#"<draw:object><office:document><office:automatic-styles><style:style style:name="ch1"/></office:automatic-styles><office:body><office:chart>{CHART}</office:chart></office:body></office:document></draw:object>"#
        ),
    );
    let flat = flat(PRESENTATION, "presentation", &inline);
    assert_eq!(markdown(flat.as_bytes()), [expected]);
}

#[test]
fn takes_a_missing_slide_title_from_the_largest_text_near_the_top() {
    let styles = r#"<style:style style:name="Big" style:family="text"><style:text-properties fo:font-size="28pt" fo:font-weight="bold"/></style:style><style:style style:name="Small" style:family="text"><style:text-properties fo:font-size="18pt"/></style:style>"#;
    let shape = |y: f64, body: &str| {
        format!(
            r#"<draw:custom-shape svg:x="1cm" svg:y="{y}cm" svg:width="20cm" svg:height="3cm">{body}</draw:custom-shape>"#
        )
    };
    let page = format!(
        r#"<draw:page draw:master-page-name="Default">{}{}</draw:page>"#,
        shape(
            8.0,
            r#"<text:p><text:span text:style-name="Small">Details below</text:span></text:p>"#
        ),
        shape(
            1.0,
            r#"<text:p><text:span text:style-name="Big">Quarterly review</text:span></text:p><text:p><text:span text:style-name="Small">Prepared for the board</text:span></text:p>"#
        ),
    );
    assert_eq!(
        markdown(&odp(styles, &page)),
        ["# Quarterly review\n\nPrepared for the board\n\nDetails below"]
    );
}
