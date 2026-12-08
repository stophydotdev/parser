use std::io::{Cursor, Write};

use parser::{ExtractError, ExtractOptions, Format, extract};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

const NAMESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[derive(Default)]
struct Slide {
    shapes: String,
    hidden: bool,
    notes: Option<String>,
    /// Extra relationships as (ID, type, target relative to the slide) and their parts.
    rels: Vec<(&'static str, &'static str, &'static str)>,
    parts: Vec<(&'static str, String)>,
}

fn slide(shapes: impl Into<String>) -> Slide {
    Slide {
        shapes: shapes.into(),
        ..Slide::default()
    }
}

fn package(files: &[(String, String)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        zip.start_file(
            name.as_str(),
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn rels(entries: &[(String, String, String)]) -> String {
    let entries: String = entries
        .iter()
        .map(|(id, kind, target)| {
            format!(r#"<Relationship Id="{id}" Type="{RELATIONSHIPS}/{kind}" Target="{target}"/>"#)
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{entries}</Relationships>"#
    )
}

fn tree(shapes: &str) -> String {
    format!(
        r#"<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld>"#
    )
}

/// A deck whose slides use one layout with a title, a subtitle, and a body
/// placeholder, on a master whose body text is bulleted.
fn deck(slides: &[Slide]) -> Vec<u8> {
    let mut files = vec![
        (
            "[Content_Types].xml".to_owned(),
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>"#.to_owned(),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".to_owned(),
            format!(
                r#"<p:sldLayout {NAMESPACES}>{}</p:sldLayout>"#,
                tree(&[
                    shape(r#"<p:ph type="title"/>"#, &at(0, 0, 9_000_000, 1_000_000), &para("Click to add title")),
                    shape(r#"<p:ph type="subTitle" idx="1"/>"#, &at(0, 4_000_000, 9_000_000, 1_000_000), &format!(r#"<a:lstStyle><a:lvl1pPr><a:buNone/></a:lvl1pPr></a:lstStyle>{}"#, para("Click to add subtitle"))),
                    shape(r#"<p:ph idx="2"/>"#, &at(0, 1_200_000, 9_000_000, 2_000_000), &para("Click to add text")),
                    shape(r#"<p:ph type="sldNum" idx="12"/>"#, &at(8_000_000, 6_000_000, 500_000, 300_000), ""),
                ]
                .concat())
            ),
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_owned(),
            rels(&[("rId1".into(), "slideMaster".into(), "../slideMasters/slideMaster1.xml".into())]),
        ),
        (
            "ppt/slideMasters/slideMaster1.xml".to_owned(),
            format!(
                r#"<p:sldMaster {NAMESPACES}>{}<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:buChar char="•"/></a:lvl1pPr><a:lvl2pPr><a:buChar char="–"/></a:lvl2pPr><a:lvl3pPr><a:buChar char="•"/></a:lvl3pPr></p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>"#,
                tree(&shape(r#"<p:ph type="body" idx="1"/>"#, &at(0, 1_000_000, 9_000_000, 5_000_000), ""))
            ),
        ),
    ];
    let mut slide_rels = Vec::new();
    let mut ids = String::new();
    for (index, slide) in slides.iter().enumerate() {
        let number = index + 1;
        let id = format!("rId{}", number + 10);
        // List slides in reverse file order to prove that presentation order wins.
        slide_rels.push((
            id.clone(),
            "slide".to_owned(),
            format!("slides/slide{}.xml", slides.len() - index),
        ));
        ids.push_str(&format!(r#"<p:sldId id="{}" r:id="{id}"/>"#, 255 + number));
        let file = slides.len() - index;
        let show = if slide.hidden { r#" show="0""# } else { "" };
        files.push((
            format!("ppt/slides/slide{file}.xml"),
            format!(
                r#"<p:sld {NAMESPACES}{show}>{}</p:sld>"#,
                tree(&slide.shapes)
            ),
        ));
        let mut entries = vec![(
            "rId1".to_owned(),
            "slideLayout".to_owned(),
            "../slideLayouts/slideLayout1.xml".to_owned(),
        )];
        if let Some(notes) = &slide.notes {
            entries.push((
                "rId2".into(),
                "notesSlide".into(),
                format!("../notesSlides/notesSlide{file}.xml"),
            ));
            files.push((
                format!("ppt/notesSlides/notesSlide{file}.xml"),
                format!(
                    r#"<p:notes {NAMESPACES}>{}</p:notes>"#,
                    tree(
                        &[
                            shape(r#"<p:ph type="sldImg"/>"#, "", ""),
                            shape(r#"<p:ph type="body" idx="1"/>"#, "", notes),
                            shape(
                                r#"<p:ph type="sldNum" idx="5"/>"#,
                                "",
                                &para(&number.to_string())
                            ),
                        ]
                        .concat()
                    )
                ),
            ));
        }
        for (id, kind, target) in &slide.rels {
            entries.push(((*id).into(), (*kind).into(), (*target).into()));
        }
        for (name, content) in &slide.parts {
            files.push(((*name).into(), content.clone()));
        }
        files.push((
            format!("ppt/slides/_rels/slide{file}.xml.rels"),
            rels(&entries),
        ));
    }
    files.push((
        "ppt/presentation.xml".to_owned(),
        format!(r#"<p:presentation {NAMESPACES}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/></p:presentation>"#),
    ));
    files.push((
        "ppt/_rels/presentation.xml.rels".to_owned(),
        rels(&slide_rels),
    ));
    package(&files)
}

fn shape(placeholder: &str, xfrm: &str, body: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Shape"/><p:cNvSpPr/><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr>{xfrm}</p:spPr><p:txBody><a:bodyPr/>{body}</p:txBody></p:sp>"#
    )
}

fn text_box(x: i64, y: i64, text: &str) -> String {
    shape("", &at(x, y, 2_000_000, 500_000), &para(text))
}

fn named_box(name: &str, y: i64, body: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody><a:bodyPr/>{body}</p:txBody></p:sp>"#,
        at(0, y, 8_000_000, 1_000_000)
    )
}

fn sized(size: u32, text: &str) -> String {
    format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="{size}"/><a:t>{text}</a:t></a:r></a:p>"#)
}

fn at(x: i64, y: i64, width: i64, height: i64) -> String {
    format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{width}" cy="{height}"/></a:xfrm>"#)
}

fn para(text: &str) -> String {
    format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{text}</a:t></a:r></a:p>")
}

fn level(level: u8, properties: &str, text: &str) -> String {
    format!(r#"<a:p><a:pPr lvl="{level}">{properties}</a:pPr><a:r><a:t>{text}</a:t></a:r></a:p>"#)
}

fn markdown(deck: &[u8]) -> Vec<(usize, String)> {
    extract(deck, ExtractOptions::default())
        .unwrap()
        .pages
        .into_iter()
        .map(|page| (page.number, page.markdown))
        .collect()
}

#[test]
fn detects_presentations_from_content_types() {
    let presentation = deck(&[slide("")]);
    assert_eq!(Format::detect(&presentation), Some(Format::Pptx));

    let other = package(&[(
        "[Content_Types].xml".to_owned(),
        r#"<Types><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_owned(),
    )]);
    assert_eq!(Format::detect(&other), Some(Format::Docx));
}

#[test]
fn numbers_visible_slides_in_presentation_order() {
    let presentation = deck(&[
        slide(shape(r#"<p:ph type="title"/>"#, "", &para("First"))),
        Slide {
            hidden: true,
            ..slide(shape(r#"<p:ph type="title"/>"#, "", &para("Hidden")))
        },
        slide(shape(r#"<p:ph type="title"/>"#, "", &para("Third"))),
    ]);
    let document = extract(&presentation, ExtractOptions::default()).unwrap();
    assert_eq!(document.total_pages, 3);
    assert_eq!(
        markdown(&presentation),
        [(1, "# First".to_owned()), (3, "# Third".to_owned())]
    );

    let range = extract(
        &presentation,
        ExtractOptions {
            pages: Some(2..=3),
            ..ExtractOptions::default()
        },
    )
    .unwrap();
    assert_eq!(range.pages.len(), 1);
    assert_eq!(range.pages[0].number, 3);
    assert_eq!(
        extract(
            &presentation,
            ExtractOptions {
                pages: Some(4..=4),
                ..ExtractOptions::default()
            }
        ),
        Err(ExtractError::PageOutOfRange {
            page: 4,
            total_pages: 3
        })
    );
}

#[test]
fn nests_inherited_bullets_and_keeps_unbulleted_paragraphs() {
    let body = [
        level(0, "", "Hazards"),
        level(1, "", "Falls"),
        level(2, "", "Ladders"),
        level(1, "", "Electrical"),
        level(0, "<a:buNone/>", "Plain paragraph"),
        level(0, r#"<a:buAutoNum type="arabicPeriod"/>"#, "Plan"),
        level(0, r#"<a:buAutoNum type="arabicPeriod"/>"#, "Train"),
        "<a:p><a:endParaRPr/></a:p>".to_owned(),
    ]
    .concat();
    let presentation = deck(&[slide(
        [
            shape(r#"<p:ph type="title"/>"#, "", &para("Safety &amp; health")),
            shape(r#"<p:ph idx="2"/>"#, "", &body),
        ]
        .concat(),
    )]);
    assert_eq!(
        markdown(&presentation)[0].1,
        "# Safety & health\n\n- Hazards\n  - Falls\n    - Ladders\n  - Electrical\n\nPlain paragraph\n\n1. Plan\n2. Train"
    );
}

#[test]
fn orders_title_subtitle_placeholders_then_shapes_by_position() {
    let shapes = [
        text_box(5_000_000, 3_000_000, "Right"),
        text_box(0, 3_050_000, "Left"),
        text_box(0, 2_000_000, "Top"),
        text_box(0, 9_000_000, "Off the slide"),
        text_box(0, 0, "Hidden shape").replace(r#"name="Shape""#, r#"name="Shape" hidden="1""#),
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="8" name="Hidden group" hidden="1"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>"#,
            text_box(0, 0, "In a hidden group")
        ),
        shape(r#"<p:ph idx="2"/>"#, "", &para("Body")),
        shape(r#"<p:ph type="subTitle" idx="1"/>"#, "", &para("Subtitle")),
        shape(r#"<p:ph type="sldNum" idx="12"/>"#, "", &para("7")),
        shape(r#"<p:ph type="title"/>"#, "", &para("Title")),
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="5000000"/><a:ext cx="1000000" cy="1000000"/><a:chOff x="0" y="0"/><a:chExt cx="2000000" cy="2000000"/></a:xfrm></p:grpSpPr>{}{}</p:grpSp>"#,
            text_box(1_000_000, 0, "Group right"),
            text_box(0, 0, "Group left"),
        ),
    ]
    .concat();
    assert_eq!(
        markdown(&deck(&[slide(shapes)]))[0].1,
        "# Title\n\nSubtitle\n\n- Body\n\nTop\n\nLeft\n\nRight\n\nGroup left\n\nGroup right"
    );
}

#[test]
fn converts_tables_images_and_notes() {
    let cell = |text: &str, attributes: &str| {
        format!(
            r#"<a:tc{attributes}><a:txBody><a:bodyPr/>{}</a:txBody><a:tcPr/></a:tc>"#,
            para(text)
        )
    };
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="1000000"/><a:ext cx="4000000" cy="1000000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="1"/><a:gridCol w="1"/></a:tblGrid><a:tr h="1">{}{}</a:tr><a:tr h="1">{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        cell("Hazard", ""),
        cell("Control | fix", ""),
        cell("Noise spans", r#" gridSpan="2""#),
        cell("", r#" hMerge="1""#),
    );
    let picture = |description: &str, y: i64| {
        format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Picture 4" descr="{description}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId9"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>"#,
            at(0, y, 1_000_000, 1_000_000)
        )
    };
    let presentation = deck(&[Slide {
        notes: Some(format!(
            "{}{}",
            para("Ask about recent incidents."),
            para("Allow 5 minutes.")
        )),
        ..slide(
            [
                table,
                picture("A worker on a ladder", 3_000_000),
                picture("", 4_000_000),
            ]
            .concat(),
        )
    }]);
    assert_eq!(
        markdown(&presentation)[0].1,
        "| Hazard | Control \\| fix |\n| --- | --- |\n| Noise spans |  |\n\n![A worker on a ladder]()\n\n## Notes\n\nAsk about recent incidents.\n\nAllow 5 minutes."
    );
}

#[test]
fn promotes_title_text_when_a_slide_has_no_title_placeholder() {
    let presentation = deck(&[
        slide(
            [
                text_box(0, 0, "Above the title"),
                named_box("Title 2", 3_000_000, &para("Named title")),
            ]
            .concat(),
        ),
        slide(named_box(
            "TextBox 4",
            100_000,
            &[sized(3600, "Big idea"), sized(2000, "Supporting text")].concat(),
        )),
        slide(
            [
                named_box("TextBox 4", 100_000, &sized(3600, "Left")),
                named_box("TextBox 5", 2_000_000, &sized(3600, "Right")),
            ]
            .concat(),
        ),
        slide(
            [
                shape(r#"<p:ph type="title"/>"#, "", &para("Real title")),
                named_box("TextBox 4", 100_000, &sized(4400, "Callout")),
            ]
            .concat(),
        ),
    ]);
    assert_eq!(
        markdown(&presentation),
        [
            (1, "# Named title\n\nAbove the title".to_owned()),
            (2, "# Big idea\n\nSupporting text".to_owned()),
            (3, "Left\n\nRight".to_owned()),
            (4, "# Real title\n\nCallout".to_owned()),
        ]
    );
}

#[test]
fn cleans_alt_text_merged_table_columns_and_typed_bullets() {
    let picture = |description: &str, y: i64| {
        format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Picture 4" descr="{description}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId9"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>"#,
            at(0, y, 1_000_000, 1_000_000)
        )
    };
    let cell = |text: &str, attributes: &str| {
        format!(
            r#"<a:tc{attributes}><a:txBody><a:bodyPr/>{}</a:txBody></a:tc>"#,
            para(text)
        )
    };
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="3000000"/><a:ext cx="1" cy="1"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tr h="1">{}{}{}</a:tr><a:tr h="1">{}{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        cell("Survey", r#" gridSpan="3""#),
        cell("", r#" hMerge="1""#),
        cell("", r#" hMerge="1""#),
        cell("Sedan", r#" gridSpan="2""#),
        cell("", r#" hMerge="1""#),
        cell("Hatch", ""),
    );
    let presentation = deck(&[slide(
        [
            picture("http://example.com/clipart/worker.png", 0),
            picture(
                "A worker on a ladder&#10;&#10;Description automatically generated",
                1_000_000,
            ),
            text_box(0, 2_000_000, "•  Wear gloves"),
            table,
        ]
        .concat(),
    )]);
    assert_eq!(
        markdown(&presentation)[0].1,
        "![A worker on a ladder]()\n\n- Wear gloves\n\n| Survey |  |\n| --- | --- |\n| Sedan | Hatch |"
    );
}

#[test]
fn reads_charts_through_slide_relationships() {
    let frame = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId5"/></a:graphicData></a:graphic></p:graphicFrame>"#;
    let chart = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:pieChart><c:ser><c:tx><c:v>Share</c:v></c:tx><c:cat><c:strLit><c:pt idx="0"><c:v>Falls</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:pt idx="0"><c:v>36</c:v></c:pt></c:numLit></c:val></c:ser></c:pieChart></c:plotArea></c:chart></c:chartSpace>"#;
    let presentation = deck(&[Slide {
        rels: vec![("rId5", "chart", "../charts/chart1.xml")],
        parts: vec![("ppt/charts/chart1.xml", chart.to_owned())],
        ..slide(frame)
    }]);
    assert_eq!(
        markdown(&presentation)[0].1,
        "|  | Share |\n| --- | --- |\n| Falls | 36 |"
    );
}

#[test]
fn rejects_slides_with_too_many_shapes() {
    let presentation = deck(&[slide(text_box(0, 0, "x").repeat(10_001))]);
    assert_eq!(
        extract(&presentation, ExtractOptions::default()),
        Err(ExtractError::TooLarge)
    );
}
