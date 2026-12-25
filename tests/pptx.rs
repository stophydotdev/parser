use std::io::{Cursor, Write};

use stophy_parser::{Format, ParseError, ParseOptions, page_count, parse};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

const NAMESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[derive(Default)]
struct Slide {
    shapes: String,
    hidden: bool,
    hide_master_shapes: bool,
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
            let mode = if kind == "hyperlink" {
                r#" TargetMode="External""#
            } else {
                ""
            };
            format!(
                r#"<Relationship Id="{id}" Type="{RELATIONSHIPS}/{kind}" Target="{target}"{mode}/>"#
            )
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
    deck_with_template_text(slides, "", "")
}

fn deck_with_template_text(slides: &[Slide], layout: &str, master: &str) -> Vec<u8> {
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
                    layout.to_owned(),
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
                tree(&[
                    shape(r#"<p:ph type="body" idx="1"/>"#, &at(0, 1_000_000, 9_000_000, 5_000_000), ""),
                    master.to_owned(),
                ].concat())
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
        let master = if slide.hide_master_shapes {
            r#" showMasterSp="0""#
        } else {
            ""
        };
        files.push((
            format!("ppt/slides/slide{file}.xml"),
            format!(
                r#"<p:sld {NAMESPACES}{show}{master}>{}</p:sld>"#,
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

fn title(text: &str) -> String {
    shape(r#"<p:ph type="title"/>"#, "", &para(text))
}

fn body(paragraphs: &str) -> String {
    shape(r#"<p:ph idx="2"/>"#, "", paragraphs)
}

fn hidden(shape: &str) -> String {
    shape.replace(r#"name="Shape""#, r#"name="Shape" hidden="1""#)
}

fn picture(description: &str, y: i64) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Picture 4" descr="{description}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId9"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>"#,
        at(0, y, 1_000_000, 1_000_000)
    )
}

fn cell(paragraphs: &str, attributes: &str) -> String {
    format!(r#"<a:tc{attributes}><a:txBody><a:bodyPr/>{paragraphs}</a:txBody><a:tcPr/></a:tc>"#)
}

fn table(y: i64, rows: &[&[String]]) -> String {
    let rows: String = rows
        .iter()
        .map(|cells| format!(r#"<a:tr h="1">{}</a:tr>"#, cells.concat()))
        .collect();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="{y}"/><a:ext cx="4000000" cy="1000000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn one_slide(shapes: impl Into<String>) -> String {
    markdown(&deck(&[slide(shapes)])).remove(0).1
}

fn markdown(deck: &[u8]) -> Vec<(usize, String)> {
    parse(deck, ParseOptions::default())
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
        slide(title("First")),
        Slide {
            hidden: true,
            ..slide(title("Hidden"))
        },
        slide(title("Third")),
    ]);
    let document = parse(&presentation, ParseOptions::default()).unwrap();
    assert_eq!(document.total_pages, 3);
    assert_eq!(page_count(&presentation, None), Ok(3));
    assert_eq!(
        markdown(&presentation),
        [(1, "# First".to_owned()), (3, "# Third".to_owned())]
    );

    let range = parse(
        &presentation,
        ParseOptions {
            pages: Some(2..=3),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(range.pages.len(), 1);
    assert_eq!(range.pages[0].number, 3);
    assert_eq!(
        parse(
            &presentation,
            ParseOptions {
                pages: Some(4..=4),
                ..ParseOptions::default()
            }
        ),
        Err(ParseError::PageOutOfRange {
            page: 4,
            total_pages: 3
        })
    );
}

#[test]
fn nests_inherited_bullets_and_keeps_unbulleted_paragraphs() {
    let paragraphs = [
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
    assert_eq!(
        one_slide([title("Safety &amp; health"), body(&paragraphs)].concat()),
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
        hidden(&text_box(0, 0, "Hidden shape")),
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="8" name="Hidden group" hidden="1"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>"#,
            text_box(0, 0, "In a hidden group")
        ),
        body(&para("Body")),
        shape(r#"<p:ph type="subTitle" idx="1"/>"#, "", &para("Subtitle")),
        shape(r#"<p:ph type="sldNum" idx="12"/>"#, "", &para("7")),
        title("Title"),
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="5000000"/><a:ext cx="1000000" cy="1000000"/><a:chOff x="0" y="0"/><a:chExt cx="2000000" cy="2000000"/></a:xfrm></p:grpSpPr>{}{}</p:grpSp>"#,
            text_box(1_000_000, 0, "Group right"),
            text_box(0, 0, "Group left"),
        ),
    ]
    .concat();
    assert_eq!(
        one_slide(shapes),
        "# Title\n\nSubtitle\n\n- Body\n\nTop\n\nLeft\n\nRight\n\nGroup left\n\nGroup right"
    );
}

#[test]
fn converts_tables_images_footers_and_notes() {
    let bullets = [
        level(0, r#"<a:buChar char="•"/>"#, "Masks"),
        level(0, r#"<a:buChar char="•"/>"#, "Water spray"),
    ]
    .concat();
    let table = table(
        1_000_000,
        &[
            &[cell(&para("Hazard"), ""), cell(&para("Control | fix"), "")],
            &[
                cell(&para("Noise spans"), r#" gridSpan="2""#),
                cell(&para(""), r#" hMerge="1""#),
            ],
            &[cell(&para("Dust"), ""), cell(&bullets, "")],
        ],
    );
    let presentation = deck(&[Slide {
        notes: Some(format!(
            "{}{}",
            para("Ask about recent incidents."),
            para("Allow 5 minutes.")
        )),
        ..slide(
            [
                shape(
                    r#"<p:ph type="ftr" idx="11"/>"#,
                    &at(0, 6_000_000, 4_000_000, 300_000),
                    &para("Safety week 2024"),
                ),
                table,
                picture("A worker on a ladder", 3_000_000),
                picture("", 4_000_000),
            ]
            .concat(),
        )
    }]);
    assert_eq!(
        markdown(&presentation)[0].1,
        "| Hazard | Control \\| fix |\n| --- | --- |\n| Noise spans |  |\n| Dust | • Masks • Water spray |\n\nA worker on a ladder\n\nSafety week 2024\n\n> Speaker notes:\n>\n> Ask about recent incidents.\n>\n> Allow 5 minutes."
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
                title("Real title"),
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
    let merged = cell(&para(""), r#" hMerge="1""#);
    let table = table(
        3_000_000,
        &[
            &[
                cell(&para("Survey"), r#" gridSpan="3""#),
                merged.clone(),
                merged.clone(),
            ],
            &[
                cell(&para("Sedan"), r#" gridSpan="2""#),
                merged,
                cell(&para("Hatch"), ""),
            ],
        ],
    );
    let shapes = [
        picture("http://example.com/clipart/worker.png", 0),
        picture(
            "A worker on a ladder&#10;&#10;Description automatically generated",
            1_000_000,
        ),
        picture("Macintosh HD:Users:me:Desktop:IDC Logo.gif", 1_500_000),
        text_box(0, 2_000_000, "•  Wear gloves"),
        table,
    ]
    .concat();
    assert_eq!(
        one_slide(shapes),
        "- Wear gloves\n\n| Survey |  |\n| --- | --- |\n| Sedan | Hatch |"
    );
}

#[test]
fn writes_run_emphasis_links_and_escapes() {
    let run = |attributes: &str, text: &str| {
        format!(r#"<a:r><a:rPr {attributes}/><a:t>{text}</a:t></a:r>"#)
    };
    let linked = |id: &str, attributes: &str, text: &str| {
        format!(
            r#"<a:r><a:rPr {attributes}><a:hlinkClick r:id="{id}"/></a:rPr><a:t>{text}</a:t></a:r>"#
        )
    };
    let sentence = [
        run("", "Read the "),
        linked("rId7", r#"b="1""#, "safety"),
        linked("rId7", "", " rules"),
        run(r#"i="1""#, " today"),
        run(r#"b="1""#, ":"),
        run(r#"strike="sngStrike""#, " old"),
        linked("rId8", "", " *note*"),
    ]
    .concat();
    let inherited = [
        r#"<a:lstStyle><a:lvl1pPr><a:defRPr b="1"/></a:lvl1pPr></a:lstStyle><a:p>"#,
        &run("", "Inherited"),
        &run(r#"b="0""#, " plain"),
        "</a:p>",
    ]
    .concat();
    let presentation = deck(&[Slide {
        rels: vec![
            ("rId7", "hyperlink", "https://example.gov/rules"),
            ("rId8", "hyperlink", "javascript:alert(1)"),
        ],
        ..slide(
            [
                shape(
                    r#"<p:ph type="title"/>"#,
                    "",
                    &format!(
                        "<a:p>{}{}</a:p>",
                        run(r#"b="1""#, "Bold "),
                        run(r#"b="1""#, "title")
                    ),
                ),
                shape(
                    "",
                    &at(0, 1_000_000, 8_000_000, 500_000),
                    &format!("<a:p>{sentence}</a:p>"),
                ),
                shape("", &at(0, 2_000_000, 8_000_000, 500_000), &inherited),
            ]
            .concat(),
        )
    }]);
    assert_eq!(
        markdown(&presentation)[0].1,
        "# Bold title\n\nRead the [**safety** rules](https://example.gov/rules) *today:* ~~old~~ \\*note\\*\n\n**Inherited** plain"
    );
}

#[test]
fn numbers_items_from_their_scheme_and_start() {
    let numbered = |kind: &str, start: &str| format!(r#"<a:buAutoNum type="{kind}"{start}/>"#);
    let paragraphs = [
        level(0, &numbered("arabicPeriod", r#" startAt="4""#), "Fourth"),
        level(1, "", "Detail"),
        level(0, &numbered("arabicPeriod", r#" startAt="4""#), "Fifth"),
        level(1, &numbered("alphaLcParenR", ""), "Option"),
        level(1, &numbered("alphaLcParenR", ""), "Choice"),
        level(0, "<a:buNone/>", "Break"),
        level(0, &numbered("romanUcPeriod", ""), "Restart"),
    ]
    .concat();
    assert_eq!(
        one_slide(body(&paragraphs)),
        "4. Fourth\n   - Detail\n5. Fifth\n   - a) Option\n   - b) Choice\n\nBreak\n\n- I. Restart"
    );
}

#[test]
fn reads_each_column_heading_with_the_list_below_it() {
    let bullets = |items: [&str; 2]| {
        items
            .map(|item| level(0, r#"<a:buChar char="•"/>"#, item))
            .concat()
    };
    let column = |x: i64, heading: &str, items: [&str; 2]| {
        [
            shape("", &at(x, 1_000_000, 4_000_000, 400_000), &para(heading)),
            shape("", &at(x, 1_450_000, 4_000_000, 2_000_000), &bullets(items)),
        ]
        .concat()
    };
    assert_eq!(
        one_slide(
            [
                column(0, "Do", ["Plan", "Test"]),
                column(5_000_000, "Avoid", ["Guessing", "Rushing"]),
            ]
            .concat()
        ),
        "Do\n\n- Plan\n- Test\n\nAvoid\n\n- Guessing\n- Rushing"
    );
}

#[test]
fn finds_titles_in_hidden_split_and_body_placeholders() {
    let bold = |text: &str| format!(r#"<a:p><a:r><a:rPr b="1"/><a:t>{text}</a:t></a:r></a:p>"#);
    let sized_bold = |size: u32, text: &str| {
        format!(r#"<a:p><a:r><a:rPr sz="{size}" b="1"/><a:t>{text}</a:t></a:r></a:p>"#)
    };
    let presentation = deck(&[
        slide(
            [
                hidden(&title("Accessible title")),
                text_box(0, 1_000_000, "Visible text"),
            ]
            .concat(),
        ),
        slide(shape(
            r#"<p:ph type="ctrTitle"/>"#,
            "",
            &[bold("PROJECT KICKOFF"), para("[Project Name]")].concat(),
        )),
        slide(
            [
                body(&format!(
                    r#"<a:lstStyle><a:lvl1pPr><a:buNone/><a:defRPr sz="4400"/></a:lvl1pPr></a:lstStyle>{}"#,
                    para("Air Toxics Strategy")
                )),
                named_box("TextBox 3", 5_000_000, &sized(2000, "For group leaders")),
            ]
            .concat(),
        ),
        slide(named_box(
            "TextBox 21",
            100_000,
            &[sized_bold(2400, "Network Colors"), sized(2400, "Adjust shade, not hue.")].concat(),
        )),
    ]);
    assert_eq!(
        markdown(&presentation),
        [
            (1, "# Accessible title\n\nVisible text".to_owned()),
            (2, "# PROJECT KICKOFF\n\n[Project Name]".to_owned()),
            (3, "# Air Toxics Strategy\n\nFor group leaders".to_owned()),
            (4, "# Network Colors\n\nAdjust shade, not hue.".to_owned()),
        ]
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
        parse(&presentation, ParseOptions::default()),
        Err(ParseError::TooLarge)
    );
}

#[test]
fn the_first_broken_slide_names_the_error_every_time() {
    let mut slides: Vec<Slide> = (0..40).map(|_| slide("<p:sp></p:nvSpPr></p:sp>")).collect();
    slides[0] = slide(text_box(0, 0, "fine"));
    let bytes = deck(&slides);
    let first = parse(&bytes, ParseOptions::default());
    assert_eq!(first, Err(ParseError::PageFailed { page: 2 }));
    for _ in 0..20 {
        assert_eq!(parse(&bytes, ParseOptions::default()), first);
    }
}

#[test]
fn reads_visible_layout_and_master_text_in_each_slide() {
    let main = || slide(body(&para("Main text")));
    let hidden_master = Slide {
        hide_master_shapes: true,
        ..main()
    };
    let number = shape(
        "",
        &at(0, 3_900_000, 2_000_000, 100_000),
        r#"<a:p><a:r><a:t>Page </a:t></a:r><a:fld type="slidenum"><a:t>‹#›</a:t></a:fld></a:p>"#,
    );
    let footer = text_box(0, 6_000_000, "Review copy");
    let layout = [footer.clone(), number].concat();
    let master = [
        footer,
        text_box(0, 200_000, "Research Division"),
        text_box(0, 9_000_000, "Outside slide"),
    ]
    .concat();
    let bytes = deck_with_template_text(&[main(), hidden_master], &layout, &master);
    assert_eq!(
        markdown(&bytes),
        [
            (
                1,
                "Research Division\n\n- Main text\n\nReview copy".to_owned()
            ),
            (2, "- Main text\n\nReview copy".to_owned()),
        ]
    );
}

mod template_text {
    use proptest::prelude::*;

    use super::{body, deck_with_template_text, markdown, para, slide, text_box};

    fn boxes(label: &'static str) -> impl Strategy<Value = Vec<(String, i64)>> {
        prop::collection::vec(("[a-z]{3,8}", 0..6_300_000i64), 0..4).prop_map(move |boxes| {
            boxes
                .into_iter()
                .enumerate()
                .map(|(index, (word, y))| (format!("{label} {index} {word}"), y))
                .collect()
        })
    }

    fn drawn(boxes: &[(String, i64)]) -> String {
        boxes
            .iter()
            .map(|(text, y)| text_box(0, *y, text))
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn every_slide_shows_its_layout_text_and_master_text_unless_hidden(
            layout in boxes("Layout"),
            master in boxes("Master"),
            outside in "[a-z]{3,8}",
            hides in prop::collection::vec(any::<bool>(), 1..5),
        ) {
            let slides: Vec<_> = hides
                .iter()
                .enumerate()
                .map(|(index, &hide)| super::Slide {
                    hide_master_shapes: hide,
                    ..slide(body(&para(&format!("Slide {index} text"))))
                })
                .collect();
            let master_shapes = drawn(&master) + &text_box(0, 7_000_000, &format!("Outside {outside}"));
            let pages = markdown(&deck_with_template_text(&slides, &drawn(&layout), &master_shapes));
            prop_assert_eq!(pages.len(), hides.len());
            for ((number, page), &hide) in pages.iter().zip(&hides) {
                prop_assert!(page.contains(&format!("Slide {} text", number - 1)), "{page}");
                for (text, _) in &layout {
                    prop_assert!(page.contains(text.as_str()), "{text} missing: {page}");
                }
                for (text, _) in &master {
                    prop_assert_eq!(page.contains(text.as_str()), !hide, "{} on {}", text, page);
                }
                prop_assert!(!page.contains("Outside"), "{page}");
            }
        }
    }
}
