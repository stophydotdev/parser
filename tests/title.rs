use std::io::{Cursor, Write};

use parser::{Format, Options, parse};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

const DUBLIN_CORE: &str = r#"xmlns:dc="http://purl.org/dc/elements/1.1/""#;
const ODF: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0""#;

fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, content) in files {
        writer.start_file(*name, stored).unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn title(bytes: &[u8]) -> (Format, Option<String>) {
    let document = parse(bytes, &Options::new()).unwrap();
    (document.format, document.title)
}

#[test]
fn office_packages_take_the_title_from_their_core_properties() {
    let core = format!(
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" {DUBLIN_CORE}><dc:creator>Clerk</dc:creator><dc:title>Budget &amp; plan</dc:title></cp:coreProperties>"#
    );
    let documents = [
        (
            Format::Docx,
            "word/document.xml",
            "wordprocessingml.document",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Body</w:t></w:r></w:p></w:body></w:document>"#,
        ),
        (
            Format::Pptx,
            "ppt/presentation.xml",
            "presentationml.presentation",
            r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#,
        ),
        (
            Format::Xlsx,
            "xl/workbook.xml",
            "spreadsheetml.sheet",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheets/></workbook>"#,
        ),
    ];
    for (format, part, kind, xml) in documents {
        let types = format!(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{part}" ContentType="application/vnd.openxmlformats-officedocument.{kind}.main+xml"/></Types>"#
        );
        let relationships = format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="{part}"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
        );
        let titled = zip(&[
            ("[Content_Types].xml", &types),
            ("_rels/.rels", &relationships),
            (part, xml),
            ("docProps/core.xml", &core),
        ]);
        assert_eq!(title(&titled), (format, Some("Budget & plan".to_owned())));
        let untitled = zip(&[("[Content_Types].xml", &types), (part, xml)]);
        assert_eq!(title(&untitled), (format, None));
    }
}

#[test]
fn opendocument_files_take_the_title_from_their_metadata() {
    let body = "<office:body><office:text><text:p>Body</text:p></office:text></office:body>";
    let content = format!("<office:document-content {ODF}>{body}</office:document-content>");
    let meta = format!(
        "<office:document-meta {ODF} {DUBLIN_CORE}><office:meta><dc:title>Minutes</dc:title></office:meta></office:document-meta>"
    );
    let mimetype = "application/vnd.oasis.opendocument.text";
    let packaged = zip(&[
        ("mimetype", mimetype),
        ("content.xml", &content),
        ("meta.xml", &meta),
    ]);
    assert_eq!(title(&packaged), (Format::Odt, Some("Minutes".to_owned())));
    let untitled = zip(&[("mimetype", mimetype), ("content.xml", &content)]);
    assert_eq!(title(&untitled), (Format::Odt, None));

    let flat = format!(
        r#"<?xml version="1.0"?><office:document {ODF} {DUBLIN_CORE} office:mimetype="{mimetype}"><office:meta><dc:title>Minutes</dc:title></office:meta>{body}</office:document>"#
    );
    assert_eq!(
        title(flat.as_bytes()),
        (Format::Odt, Some("Minutes".to_owned()))
    );
}

#[test]
fn rtf_takes_the_title_from_its_info_group() {
    let rtf = r"{\rtf1\ansi{\info{\author Clerk}{\title Quarterly \'e9t\'e9 {\*\bkmkstart x}review}{\creatim\yr2024}}Body\par}";
    let document = parse(rtf.as_bytes(), &Options::new()).unwrap();
    assert_eq!(document.format, Format::Rtf);
    assert_eq!(document.title.as_deref(), Some("Quarterly été review"));
    assert_eq!(document.pages[0].content, "Body");
    assert_eq!(title(br"{\rtf1 Body\par}"), (Format::Rtf, None));
}

#[test]
fn feeds_take_the_channel_title_and_sitemaps_have_none() {
    let rss = r#"<rss version="2.0"><channel><title>Agency news</title><item><title>One</title></item></channel></rss>"#;
    assert_eq!(
        title(rss.as_bytes()),
        (Format::Feed, Some("Agency news".to_owned()))
    );
    let untitled = r#"<rss version="2.0"><channel><item><title>One</title></item></channel></rss>"#;
    assert_eq!(title(untitled.as_bytes()), (Format::Feed, None));
    let sitemap = r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>https://example.com/</loc></url></urlset>"#;
    assert_eq!(title(sitemap.as_bytes()), (Format::Feed, None));
}

#[test]
fn web_pages_take_the_title_element_or_else_the_open_graph_title() {
    let html = "<html><head><title>\n  Rain &amp; wind | News\n</title></head><body><p>Body</p></body></html>";
    assert_eq!(
        title(html.as_bytes()),
        (Format::Html, Some("Rain & wind | News".to_owned()))
    );
    let open_graph = r#"<html><head><meta content="Rain &amp; wind" property="OG:title"><title> </title></head><body><p>Body</p></body></html>"#;
    assert_eq!(
        title(open_graph.as_bytes()),
        (Format::Html, Some("Rain & wind".to_owned()))
    );
    assert_eq!(
        title(b"<html><body><h1>Headline</h1><p>Body</p></body></html>"),
        (Format::Html, None)
    );
}

#[test]
fn csv_has_no_title() {
    assert_eq!(
        title(b"id;name\n1;Ada\n2;Grace\n3;Edsger\n"),
        (Format::Csv, None)
    );
}
