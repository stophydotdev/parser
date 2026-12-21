//! A Word header or footer appears once, where the first section that uses it starts (#59).

use proptest::prelude::*;
use stophy_parser::Format;

use super::{as_format, parsed, zip};

const NAMESPACES: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#
);
const RELATIONSHIP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PARTS: usize = 3;

fn paragraph(properties: &str, text: &str) -> String {
    format!(
        r#"<w:p><w:pPr>{properties}</w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    )
}

fn section(part: usize) -> String {
    format!(
        r#"<w:sectPr><w:headerReference w:type="default" r:id="h{part}"/><w:footerReference w:type="default" r:id="f{part}"/></w:sectPr>"#
    )
}

/// One page per section, each with its text and the header and footer it names.
fn document(sections: &[(usize, String)]) -> Vec<u8> {
    let mut body = String::new();
    for (index, (part, text)) in sections.iter().enumerate() {
        if index + 1 == sections.len() {
            body.push_str(&paragraph("", text));
            body.push_str(&section(*part));
        } else {
            body.push_str(&paragraph(&section(*part), text));
        }
    }
    let mut relationships = String::new();
    let mut files = vec![(
        "word/document.xml".to_owned(),
        format!(r#"<w:document {NAMESPACES}><w:body>{body}</w:body></w:document>"#),
    )];
    for part in 0..PARTS {
        for (kind, tag, id, label) in [
            ("header", "hdr", 'h', "label"),
            ("footer", "ftr", 'f', "notice"),
        ] {
            relationships.push_str(&format!(
                r#"<Relationship Id="{id}{part}" Type="{RELATIONSHIP}/{kind}" Target="{kind}{part}.xml"/>"#
            ));
            files.push((
                format!("word/{kind}{part}.xml"),
                format!(
                    r#"<w:{tag} {NAMESPACES}>{}</w:{tag}>"#,
                    paragraph("", &format!("Part {part} {label}"))
                ),
            ));
        }
    }
    files.push((
        "word/_rels/document.xml.rels".to_owned(),
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relationships}</Relationships>"#),
    ));
    files.push((
        "[Content_Types].xml".to_owned(),
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_owned(),
    ));
    let files: Vec<(&str, String)> = files
        .iter()
        .map(|(name, xml)| (name.as_str(), xml.clone()))
        .collect();
    zip(&files)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn each_running_part_appears_where_its_first_section_starts(
        sections in prop::collection::vec((0..PARTS, "[A-Z][a-z]{2,10}( [a-z]{2,8}){0,6}"), 1..8),
    ) {
        let pages: Vec<String> = parsed(&document(&sections), as_format(Format::Docx))
            .pages
            .into_iter()
            .map(|page| page.markdown)
            .collect();
        let expected: Vec<String> = sections
            .iter()
            .enumerate()
            .map(|(index, (part, text))| {
                if sections[..index].iter().all(|(earlier, _)| earlier != part) {
                    format!("Part {part} label\n\n{text}\n\nPart {part} notice")
                } else {
                    text.clone()
                }
            })
            .collect();
        prop_assert_eq!(pages, expected);
    }
}
