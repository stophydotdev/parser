use std::io::{Cursor, Write};

use stophy_parser::{ExtractError, ExtractOptions, Format, extract};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

const NAMESPACES: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
    r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" "#,
    r#"xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" "#,
    r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#,
);
const RELATIONSHIP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn zip(files: &[(&str, String)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Packages a document body with optional parts such as `("styles", xml)`.
fn docx(body: &str, parts: &[(&str, &str)]) -> Vec<u8> {
    let mut files = vec![
        (
            "[Content_Types].xml",
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
                r#"<Default Extension="xml" ContentType="application/xml"/>"#,
                r#"<Override PartName="/word/document.xml" "#,
                r#"ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
                "</Types>"
            )
            .to_owned(),
        ),
        (
            "word/document.xml",
            format!(r#"<w:document {NAMESPACES}><w:body>{body}</w:body></w:document>"#),
        ),
    ];
    let mut relationships = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
        <Relationship Id="rIdLink" Type="{RELATIONSHIP}/hyperlink" Target="https://www.cms.gov/" TargetMode="External"/>
        <Relationship Id="rIdImage" Type="{RELATIONSHIP}/image" Target="media/image1.png"/>"#
    );
    for (kind, xml) in parts {
        let relationship = match *kind {
            "header2" => "header",
            "footer2" => "footer",
            kind => kind,
        };
        relationships.push_str(&format!(
            r#"<Relationship Id="rId{kind}" Type="{RELATIONSHIP}/{relationship}" Target="{kind}.xml"/>"#
        ));
        files.push((
            match *kind {
                "styles" => "word/styles.xml",
                "numbering" => "word/numbering.xml",
                "footnotes" => "word/footnotes.xml",
                "endnotes" => "word/endnotes.xml",
                "header" => "word/header.xml",
                "header2" => "word/header2.xml",
                "footer" => "word/footer.xml",
                "footer2" => "word/footer2.xml",
                _ => "word/settings.xml",
            },
            xml.replace("<w:root>", &format!("<w:root {NAMESPACES}>")),
        ));
    }
    relationships.push_str("</Relationships>");
    files.push(("word/_rels/document.xml.rels", relationships));
    zip(&files)
}

fn p(runs: &str) -> String {
    format!("<w:p>{runs}</w:p>")
}

fn styled(properties: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{properties}</w:pPr>{runs}</w:p>")
}

fn r(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn formatted(properties: &str, text: &str) -> String {
    format!(r#"<w:r><w:rPr>{properties}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn markdown(bytes: &[u8]) -> Vec<String> {
    extract(bytes, ExtractOptions::default())
        .unwrap()
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

fn single_page(body: &str, parts: &[(&str, &str)]) -> String {
    let pages = markdown(&docx(body, parts));
    assert_eq!(pages.len(), 1, "{pages:#?}");
    pages.into_iter().next().unwrap()
}

#[test]
fn detects_word_packages_from_their_content_types() {
    let document = docx(&p(&r("Hello")), &[]);
    assert_eq!(Format::detect(&document), Some(Format::Docx));
    assert_eq!(markdown(&document), ["Hello"]);

    let other = zip(&[
        ("[Content_Types].xml", "<Types/>".to_owned()),
        ("a.txt", "x".to_owned()),
    ]);
    assert_eq!(Format::detect(&other), Some(Format::Zip));

    let broken = zip(&[
        (
            "[Content_Types].xml",
            String::from_utf8(docx_types()).unwrap(),
        ),
        ("word/document.xml", "<w:document><w:body><w:p>".to_owned()),
    ]);
    assert_eq!(
        extract(&broken, ExtractOptions::default()),
        Err(ExtractError::InvalidDocx)
    );
}

fn docx_types() -> Vec<u8> {
    concat!(
        r#"<Types><Override PartName="/word/document.xml" "#,
        r#"ContentType="application/vnd.ms-word.document.macroEnabled.main+xml"/></Types>"#
    )
    .as_bytes()
    .to_vec()
}

const STYLES: &str = r#"<w:root>
    <w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>
    <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
    <w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/></w:style>
    <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/>
        <w:pPr><w:keepNext/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
    <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style>
    <w:style w:type="paragraph" w:styleId="Custom"><w:name w:val="Agency Heading"/><w:basedOn w:val="Heading2"/></w:style>
    <w:style w:type="paragraph" w:styleId="TOCHeading"><w:name w:val="TOC Heading"/><w:basedOn w:val="Heading1"/>
        <w:pPr><w:outlineLvl w:val="9"/></w:pPr></w:style>
    <w:style w:type="paragraph" w:styleId="Emphatic"><w:name w:val="Emphatic"/><w:rPr><w:i/></w:rPr></w:style>
    <w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style>
</w:root>"#;

#[test]
fn headings_come_from_styles_and_outline_levels() {
    let body = [
        styled(r#"<w:pStyle w:val="Title"/>"#, &r("Annual Report")),
        styled(
            r#"<w:pStyle w:val="Heading1"/>"#,
            &formatted("<w:i/>", "Scope"),
        ),
        styled(r#"<w:pStyle w:val="Custom"/>"#, &r("Details")),
        styled(r#"<w:outlineLvl w:val="2"/>"#, &r("Direct")),
        styled(r#"<w:pStyle w:val="TOCHeading"/>"#, &r("Contents")),
        styled(r#"<w:pStyle w:val="Heading1"/>"#, ""),
    ]
    .concat();
    assert_eq!(
        single_page(&body, &[("styles", STYLES)]),
        "# Annual Report\n\n## *Scope*\n\n### Details\n\n#### Direct\n\n**Contents**"
    );

    let untitled = styled(r#"<w:pStyle w:val="Heading1"/>"#, &r("Scope"));
    assert_eq!(single_page(&untitled, &[("styles", STYLES)]), "# Scope");
}

#[test]
fn runs_keep_emphasis_and_drop_hidden_or_deleted_text() {
    let body = [
        p(&[
            r("Plain "),
            formatted("<w:b/>", "bold"),
            r(" and "),
            formatted("<w:i/><w:b w:val=\"0\"/>", "italic"),
            r(", "),
            formatted("<w:strike/>", "struck"),
            r(", "),
            formatted(r#"<w:rStyle w:val="Strong"/>"#, "strong"),
            r(" "),
            formatted("<w:caps/>", "loud"),
            formatted("<w:vanish/>", " secret"),
            r#"<w:del w:id="1"><w:r><w:delText>old</w:delText></w:r></w:del>"#.to_owned(),
            r#"<w:ins w:id="2"><w:r><w:t xml:space="preserve"> new</w:t></w:r></w:ins>"#.to_owned(),
            r#"<w:r><w:tab/><w:t>tabbed</w:t><w:br/><w:t>next line</w:t></w:r>"#.to_owned(),
        ]
        .concat()),
        styled(
            r#"<w:pStyle w:val="Emphatic"/>"#,
            &[r("Styled "), formatted("<w:i w:val=\"false\"/>", "upright")].concat(),
        ),
        p(&r(
            "Stars * and _under_scores_ and C:\\path and &lt;Insert Name&gt; &amp; more",
        )),
    ]
    .concat();
    assert_eq!(
        single_page(&body, &[("styles", STYLES)]),
        "Plain **bold** and *italic*, ~~struck~~, **strong** LOUD new tabbed\\\nnext line\n\n\
         *Styled* upright\n\n\
         Stars * and \\_under_scores\\_ and C:\\path and \\<Insert Name> & more"
    );
}

#[test]
fn hyperlinks_resolve_relationships_and_fields() {
    let body = p(&[
        r#"<w:hyperlink r:id="rIdLink"><w:r><w:t>CMS</w:t></w:r></w:hyperlink>"#,
        &r(", "),
        r#"<w:hyperlink w:anchor="_Toc1"><w:r><w:t>Intro</w:t></w:r></w:hyperlink>"#,
        &r(", "),
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> HYPERLINK "https://example.gov/a b" \o "tip" </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        &formatted("<w:b/>", "site"),
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        &r(", page "),
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGEREF _Toc1 \h</w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:fldSimple w:instr=" HYPERLINK &quot;mailto:help@example.gov&quot; "><w:r><w:t> mail</w:t></w:r></w:fldSimple>"#,
        r#"<w:hyperlink r:id="rIdMissing"><w:r><w:t>, dangling</w:t></w:r></w:hyperlink>"#,
    ]
    .concat());
    assert_eq!(
        single_page(&body, &[]),
        "[CMS](https://www.cms.gov/), Intro, [**site**](https://example.gov/a%20b), page 7 \
         [mail](mailto:help@example.gov), dangling"
    );
}

const SIZED_STYLES: &str = r#"<w:root>
    <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:rPr><w:sz w:val="22"/></w:rPr></w:style>
    <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:sz w:val="32"/></w:rPr></w:style>
    <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:rPr><w:sz w:val="26"/></w:rPr></w:style>
</w:root>"#;

#[test]
fn short_paragraphs_in_a_larger_font_become_headings() {
    let body_text = p(&r(
        "Body text sets the common font size for the whole document, so it runs long.",
    ));
    let sized = |size: u32, text: &str| {
        p(&formatted(
            &format!(r#"<w:b/><w:sz w:val="{size}"/>"#),
            text,
        ))
    };
    let styled_document = [
        sized(28, "Version 2.0"),
        sized(36, "Introduction"),
        body_text.clone(),
        styled(r#"<w:pStyle w:val="Heading1"/>"#, &r("Scope")),
        sized(28, "Details"),
        sized(36, "A large sentence ends with a period."),
        sized(22, "Bold only"),
        styled(r#"<w:pStyle w:val="Heading2"/>"#, &r("Sub")),
    ]
    .concat();
    assert_eq!(
        single_page(&styled_document, &[("styles", SIZED_STYLES)]),
        "**Version 2.0**\n\n# Introduction\n\n\
         Body text sets the common font size for the whole document, so it runs long.\n\n\
         # Scope\n\n## Details\n\n**A large sentence ends with a period.**\n\n**Bold only**\n\n## Sub"
    );

    let unstyled = [
        sized(40, "Cover"),
        sized(30, "Part"),
        body_text,
        sized(40, "Next"),
    ]
    .concat();
    assert_eq!(
        single_page(&unstyled, &[("styles", SIZED_STYLES)]),
        "# Cover\n\n## Part\n\n\
         Body text sets the common font size for the whole document, so it runs long.\n\n# Next"
    );
}

const NUMBERING: &str = r#"<w:root>
    <w:abstractNum w:abstractNumId="0">
        <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
        <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="(%2)"/></w:lvl>
        <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#61623;"/></w:lvl>
    </w:abstractNum>
    <w:abstractNum w:abstractNumId="1">
        <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl>
    </w:abstractNum>
    <w:abstractNum w:abstractNumId="2">
        <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="Article %1"/></w:lvl>
        <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2"/><w:isLgl/></w:lvl>
    </w:abstractNum>
    <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
    <w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>
    <w:num w:numId="3"><w:abstractNumId w:val="2"/></w:num>
    <w:num w:numId="4"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="4"/></w:lvlOverride></w:num>
</w:root>"#;

const LIST_STYLES: &str = r#"<w:root>
    <w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/>
        <w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
    <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/>
        <w:pPr><w:numPr><w:numId w:val="3"/></w:numPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
    <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/>
        <w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr><w:outlineLvl w:val="1"/></w:pPr></w:style>
</w:root>"#;

fn item(list: u32, level: u8, text: &str) -> String {
    styled(
        &format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{list}"/></w:numPr>"#),
        &r(text),
    )
}

#[test]
fn lists_nest_and_keep_the_source_numbering() {
    let body = [
        styled(r#"<w:pStyle w:val="Heading1"/>"#, &r("General")),
        styled(r#"<w:pStyle w:val="Heading2"/>"#, &r("Scope")),
        item(1, 0, "First"),
        item(1, 1, "Sub a"),
        item(1, 2, "Bullet"),
        item(1, 1, "Sub *b*"),
        item(1, 0, "Second"),
        p(&r("Between")),
        item(2, 0, "Dot"),
        styled(r#"<w:pStyle w:val="ListBullet"/>"#, &r("Styled")),
        styled(
            r#"<w:pStyle w:val="ListBullet"/><w:numPr><w:numId w:val="0"/></w:numPr>"#,
            &r("Unlisted"),
        ),
        item(4, 0, "Restarted"),
        item(4, 0, ""),
        item(4, 0, "After empty"),
    ]
    .concat();
    assert_eq!(
        single_page(&body, &[("numbering", NUMBERING), ("styles", LIST_STYLES)]),
        "# Article I General\n\n## 1.1 Scope\n\n\
         1. First\n   - (a) Sub a\n     - Bullet\n   - (b) Sub \\*b\\*\n2. Second\n\n\
         Between\n\n\
         - Dot\n- Styled\n\n\
         Unlisted\n\n\
         4. Restarted\n6. After empty"
    );
}

fn cell(properties: &str, content: &str) -> String {
    format!("<w:tc><w:tcPr>{properties}</w:tcPr>{content}</w:tc>")
}

#[test]
fn tables_keep_headers_and_merged_cells() {
    let table = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol/><w:gridCol/><w:gridCol/></w:tblGrid>\
         <w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}</w:tr><w:tr>{}{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
        cell(r#"<w:vMerge w:val="restart"/>"#, &p(&r("Program"))),
        cell(
            r#"<w:gridSpan w:val="2"/>"#,
            &p(&formatted("<w:b/>", "Funding"))
        ),
        cell("<w:vMerge/>", &p("")),
        cell("", &p(&r("2024"))),
        cell("", &p(&r("2025"))),
        cell("", &p(&r("Medicare"))),
        cell("", &p(&r("1|2"))),
        cell(
            "",
            &[
                p(&r("A")),
                item(2, 0, "B"),
                p(&[r("C"), "<w:r><w:br/></w:r>".to_owned(), r("D")].concat())
            ]
            .concat()
        ),
    );
    let boxed = format!(
        "<w:tbl><w:tr>{}</w:tr></w:tbl>",
        cell("", &p(&r("Boxed note")))
    );
    let sparse = format!(
        "<w:tbl><w:tr><w:trPr><w:gridBefore w:val=\"1\"/></w:trPr>{}{}</w:tr><w:tr>{}{}{}</w:tr><w:tr>{}</w:tr></w:tbl>",
        cell("", &p(&r("x"))),
        cell(r#"<w:gridSpan w:val="99999999"/>"#, &p(&r("y"))),
        cell("", &p("")),
        cell("", &p(&r("a"))),
        cell("", &p(&r("b"))),
        cell("", &p("")),
    );
    assert_eq!(
        single_page(
            &[table, boxed, sparse].concat(),
            &[("numbering", NUMBERING)]
        ),
        "| Program | **Funding** |  |\n| --- | --- | --- |\n|  | 2024 | 2025 |\n\
         | Medicare | 1\\|2 | A • B C D |\n\n\
         Boxed note\n\n\
         |  | x | y |\n| --- | --- | --- |\n|  | a | b |\n|  |  |  |"
    );
}

#[test]
fn form_tables_keep_their_blank_fields() {
    let row = |cells: &[(&str, &str)]| {
        let cells: String = cells
            .iter()
            .map(|(properties, text)| cell(properties, &p(&r(text))))
            .collect();
        format!("<w:tr>{cells}</w:tr>")
    };
    let form = format!(
        "<w:tbl>{}{}{}{}</w:tbl>",
        row(&[("", ""), ("", "")]),
        row(&[(r#"<w:gridSpan w:val="2"/>"#, "Objective"), ("", "Notes")]),
        row(&[(r#"<w:gridSpan w:val="2"/>"#, "1.1"), ("", "")]),
        row(&[(r#"<w:gridSpan w:val="2"/>"#, ""), ("", "")]),
    );
    assert_eq!(
        single_page(&form, &[]),
        "| Objective | Notes |\n| --- | --- |\n| 1.1 |  |\n|  |  |"
    );
}

const FOOTNOTES: &str = r#"<w:root>
    <w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>
    <w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>
    <w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> First note.</w:t></w:r></w:p></w:footnote>
    <w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Second </w:t></w:r></w:p>
        <w:p><w:r><w:rPr><w:i/></w:rPr><w:t>note.</w:t></w:r></w:p></w:footnote>
</w:root>"#;

const ENDNOTES: &str = r#"<w:root>
    <w:endnote w:type="separator" w:id="-1"><w:p/></w:endnote>
    <w:endnote w:id="1"><w:p><w:r><w:endnoteRef/></w:r><w:r><w:t xml:space="preserve"> End note.</w:t></w:r></w:p></w:endnote>
</w:root>"#;

#[test]
fn notes_close_the_page_that_cites_them() {
    let body = [
        p(&[
            r("Alpha"),
            r#"<w:r><w:footnoteReference w:id="2"/></w:r>"#.to_owned(),
        ]
        .concat()),
        format!(
            "<w:tbl><w:tr>{}{}</w:tr></w:tbl>",
            cell(
                "",
                &p(&[
                    r("Beta"),
                    r#"<w:r><w:footnoteReference w:id="1"/></w:r>"#.to_owned()
                ]
                .concat())
            ),
            cell("", &p(&r("Cell")))
        ),
        p(r#"<w:r><w:br w:type="page"/></w:r>"#),
        p(&[
            r("Gamma"),
            r#"<w:r><w:endnoteReference w:id="1"/></w:r>"#.to_owned(),
        ]
        .concat()),
        p(&[
            r("Again"),
            r#"<w:r><w:footnoteReference w:id="2"/></w:r>"#.to_owned(),
        ]
        .concat()),
    ]
    .concat();
    let pages = markdown(&docx(
        &body,
        &[("footnotes", FOOTNOTES), ("endnotes", ENDNOTES)],
    ));
    assert_eq!(
        pages,
        [
            "Alpha[^1]\n\n| Beta[^2] | Cell |\n| --- | --- |\n\n[^1]: Second\n\n    *note.*\n\n[^2]: First note.",
            "Gamma[^i]\n\nAgain[^1]\n\n[^i]: End note.",
        ]
    );
}

#[test]
fn pages_split_at_page_and_section_breaks() {
    let body = [
        styled("<w:pageBreakBefore/>", &r("One")),
        styled("<w:pageBreakBefore/>", &r("Two")),
        styled("<w:sectPr><w:pgSz w:w=\"12240\"/></w:sectPr>", &r("Three")),
        styled(
            r#"<w:sectPr><w:type w:val="continuous"/><w:pgSz w:w="12240"/></w:sectPr>"#,
            &r("Four"),
        ),
        p(&r("Five")),
        p(&[
            r("Six"),
            r#"<w:r><w:br w:type="page"/></w:r>"#.to_owned(),
            r("Seven"),
        ]
        .concat()),
        r#"<w:sectPr><w:pgSz w:w="12240"/></w:sectPr>"#.to_owned(),
    ]
    .concat();
    let document = docx(&body, &[]);
    assert_eq!(
        markdown(&document),
        ["One", "Two\n\nThree\n\nFour", "Five\n\nSix", "Seven"]
    );

    let selected = extract(
        &document,
        ExtractOptions {
            pages: Some(2..=3),
            ..ExtractOptions::default()
        },
    )
    .unwrap();
    assert_eq!(selected.total_pages, 4);
    let numbers: Vec<usize> = selected.pages.iter().map(|page| page.number).collect();
    assert_eq!(numbers, [2, 3]);
    assert_eq!(
        extract(
            &document,
            ExtractOptions {
                pages: Some(5..=5),
                ..ExtractOptions::default()
            }
        ),
        Err(ExtractError::PageOutOfRange {
            page: 5,
            total_pages: 4
        })
    );
    assert_eq!(
        extract(
            &document,
            ExtractOptions {
                pages: Some(0..=1),
                ..ExtractOptions::default()
            }
        ),
        Err(ExtractError::InvalidPageRange)
    );

    let empty = extract(&docx("", &[]), ExtractOptions::default()).unwrap();
    assert_eq!(empty.total_pages, 1);
    assert_eq!(empty.pages[0].markdown, "");
}

#[test]
fn images_become_alt_text_and_text_boxes_are_read_once() {
    let picture = r#"<w:r><w:drawing><wp:inline><wp:docPr id="1" name="Picture 1" descr="Agency [seal]"/>
        <a:graphic><a:graphicData><pic:pic xmlns:pic="p"><pic:blipFill><a:blip r:embed="rIdImage"/></pic:blipFill></pic:pic>
        </a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#;
    let decorative = r#"<w:r><w:drawing><wp:anchor><wp:docPr id="2" name="Line"><a:extLst><a:ext>
        <a16:decorative xmlns:a16="d" val="1"/></a:ext></a:extLst></wp:docPr>
        <a:graphic><a:graphicData><a:blip r:embed="rIdImage"/></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#;
    let text_box = r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor>
        <wp:docPr id="3" name="Text Box 3"/><a:graphic><a:graphicData><wps:wsp><wps:txbx><w:txbxContent>
        <w:p><w:r><w:t>Inside box</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic>
        </wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent>
        <w:p><w:r><w:t>Inside box</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback>
        </mc:AlternateContent></w:r>"#;
    let legacy = r#"<w:r><w:pict><v:shape alt=""><v:imagedata r:id="rIdImage" o:title="Chart"/></v:shape></w:pict></w:r>"#;
    let body = [
        p(&[r("Seal: "), picture.to_owned(), decorative.to_owned()].concat()),
        p(&[r("Anchor"), text_box.to_owned()].concat()),
        p(legacy),
    ]
    .concat();
    assert_eq!(
        single_page(&body, &[]),
        "Seal: Agency [seal]\n\nAnchor\n\nInside box\n\nChart"
    );
}

#[test]
fn hostile_documents_hit_limits() {
    let depth = 40;
    let nested = format!(
        "{}{}{}",
        "<w:tbl><w:tr><w:tc>".repeat(depth),
        p(&r("deep")),
        "</w:tc></w:tr></w:tbl>".repeat(depth)
    );
    assert_eq!(
        extract(&docx(&nested, &[]), ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );

    let long_url = format!("https://example.gov/{}", "a".repeat(2000));
    let links =
        p(&r#"<w:hyperlink r:id="rIdLong"><w:r><w:t>x</w:t></w:r></w:hyperlink>"#.repeat(20_000));
    let mut document = docx(&links, &[]);
    let relationships = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
        <Relationship Id="rIdLong" Type="{RELATIONSHIP}/hyperlink" Target="{long_url}" TargetMode="External"/>
        </Relationships>"#
    );
    document = replace_part(&document, "word/_rels/document.xml.rels", &relationships);
    assert_eq!(
        extract(&document, ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );
}

fn replace_part(package: &[u8], name: &str, content: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut file, &mut text).unwrap();
        files.push((file.name().unwrap().into_owned(), text));
    }
    let files: Vec<(&str, String)> = files
        .iter()
        .map(|(entry, text)| {
            let text = if entry == name {
                content.to_owned()
            } else {
                text.clone()
            };
            (entry.as_str(), text)
        })
        .collect();
    zip(&files)
}

#[test]
fn contents_entries_nest_and_link_to_their_headings() {
    let styles = r#"<w:root>
        <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
        <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style>
        <w:style w:type="paragraph" w:styleId="TOC1"><w:name w:val="toc 1"/></w:style>
        <w:style w:type="paragraph" w:styleId="TOC2"><w:name w:val="TOC 2"/></w:style>
    </w:root>"#;
    let entry = |style: &str, anchor: &str, text: &str| {
        styled(
            &format!(r#"<w:pStyle w:val="{style}"/>"#),
            &format!(
                r#"<w:hyperlink w:anchor="{anchor}">{}</w:hyperlink>"#,
                r(text)
            ),
        )
    };
    let heading = |style: &str, bookmark: &str, text: &str| {
        styled(
            &format!(r#"<w:pStyle w:val="{style}"/>"#),
            &format!(
                r#"<w:bookmarkStart w:id="0" w:name="{bookmark}"/>{}<w:bookmarkEnd w:id="0"/>"#,
                r(text)
            ),
        )
    };
    let field = |instruction: &str, text: &str| {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{instruction}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            r(text)
        )
    };
    let body = [
        entry("TOC1", "_Toc1", "1 Purpose"),
        entry("TOC2", "_Toc2", "1.1 Scope &amp; Use"),
        entry("TOC1", "_Toc9", "Missing"),
        heading("Heading1", "_Toc1", "1 Purpose"),
        p(&[
            r("See "),
            field(r#" HYPERLINK \l "_Toc2" "#, "Scope"),
            r(" and "),
            field(r#" REF _Ref5 \h "#, "Table 2"),
            r("."),
        ]
        .concat()),
        heading("Heading2", "_Toc2", "1.1 Scope &amp; Use"),
        p(&format!(
            r#"<w:bookmarkStart w:id="1" w:name="_Ref5"/>{}"#,
            r("Table 2: Costs")
        )),
    ]
    .concat();
    assert_eq!(
        single_page(&body, &[("styles", styles)]),
        "- [1 Purpose](#1-purpose)\n  - [1.1 Scope & Use](#11-scope--use)\n- Missing\n\n\
         # 1 Purpose\n\nSee [Scope](#11-scope--use) and Table 2.\n\n\
         ## 1.1 Scope & Use\n\nTable 2: Costs"
    );
}

#[test]
fn running_headers_and_footers_frame_the_first_page_without_page_numbers() {
    let page_field = |kind: &str, cached: &str| {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {kind} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            r(cached)
        )
    };
    let header = format!(
        r#"<w:hdr {NAMESPACES}>{}{}</w:hdr>"#,
        p(&[r("Form HUD-1 "), page_field("PAGE", "3")].concat()),
        p(r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>3</w:t></w:r></w:fldSimple>"#),
    );
    let footer = format!(
        r#"<w:ftr {NAMESPACES}>{}{}</w:ftr>"#,
        p(&[
            r("Page "),
            page_field("PAGE", "3"),
            r(" of "),
            page_field("NUMPAGES", "9")
        ]
        .concat()),
        p(&[
            r("Page "),
            page_field("PAGE", "3"),
            r(" of "),
            page_field("NUMPAGES", "9"),
            r(" Revised 2024")
        ]
        .concat()),
    );
    let body = [
        p(&r("First page")),
        p(r#"<w:r><w:br w:type="page"/></w:r>"#),
        p(&r("Second page")),
        r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdheader"/><w:footerReference w:type="default" r:id="rIdfooter"/></w:sectPr>"#.to_owned(),
    ]
    .concat();
    let pages = markdown(&docx(&body, &[("header", &header), ("footer", &footer)]));
    assert_eq!(
        pages,
        ["Form HUD-1\n\nFirst page\n\nRevised 2024", "Second page"]
    );
}

#[test]
fn displays_distinct_running_parts_at_section_starts() {
    let running = |tag, label| format!(r#"<w:{tag} {NAMESPACES}>{}</w:{tag}>"#, p(&r(label)));
    let section = |header, footer| {
        format!(
            r#"<w:sectPr><w:headerReference w:type="default" r:id="{header}"/><w:footerReference w:type="default" r:id="{footer}"/></w:sectPr>"#
        )
    };
    let cover = section("rIdheader", "rIdfooter");
    let report = section("rIdheader2", "rIdfooter2");
    let bytes = docx(
        &[
            styled(&cover, &r("Cover")),
            styled(&report, &r("Report")),
            p(&r("Appendix")),
            report,
        ]
        .concat(),
        &[
            ("header", &running("hdr", "Cover label")),
            ("footer", &running("ftr", "Cover notice")),
            ("header2", &running("hdr", "Report label")),
            ("footer2", &running("ftr", "Report notice")),
        ],
    );
    assert_eq!(
        markdown(&bytes),
        [
            "Cover label\n\nCover\n\nCover notice",
            "Report label\n\nReport\n\nReport notice",
            "Appendix"
        ]
    );
}
