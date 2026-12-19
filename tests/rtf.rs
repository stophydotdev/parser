use std::ops::RangeInclusive;

use stophy_parser::{Document, Format, ParseError, ParseOptions, parse};

const FONTS: &str = r"{\fonttbl{\f0\froman\fcharset0 Times New Roman;}{\f1\fswiss\fcharset204 Arial;}{\f2\fnil\fcharset128 MS Mincho;}{\f3\fnil\fcharset2 Symbol;}{\f4\fmodern\fcharset0 Courier New;}}";

fn rtf(body: &str) -> String {
    format!(
        r"{{\rtf1\ansi\ansicpg1252\deff0{FONTS}{{\colortbl;\red0\green0\blue0;}}{{\stylesheet{{\ql \fs24 Normal;}}{{\s1\outlinelevel0\b\fs32 heading 1;}}{{\s2\b\fs28 heading 2;}}{{\s9\fs52 Title;}}{{\*\cs10 \additive Default Paragraph Font;}}}}{{\info{{\title Hidden Title}}{{\author Clerk}}}}{{\*\generator Microsoft Word 11.0;}}{body}}}"
    )
}

fn pages(document: &str) -> Vec<String> {
    parse(document.as_bytes(), ParseOptions::default())
        .unwrap()
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

fn parse_pages(document: &str, pages: RangeInclusive<usize>) -> Result<Document, ParseError> {
    parse(
        document.as_bytes(),
        ParseOptions {
            pages: Some(pages),
            ..ParseOptions::default()
        },
    )
}

fn assert_single_pages(cases: &[(&str, String, &str)]) {
    for (name, document, expected) in cases {
        assert_eq!(pages(document), [*expected], "{name}");
    }
}

#[test]
fn detects_rtf_after_whitespace_and_byte_order_mark() {
    assert_eq!(Format::detect(b"{\\rtf1 x}"), Some(Format::Rtf));
    assert_eq!(
        Format::detect(b"\xEF\xBB\xBF\r\n {\\rtf1 x}"),
        Some(Format::Rtf)
    );
    assert_eq!(Format::detect(b"{\\rt x}"), Some(Format::Text));
    assert_eq!(
        pages("\u{feff}\n{\\rtf1\\ansi Plain text.\\par}"),
        ["Plain text."]
    );
}

#[test]
fn renders_text_runs_and_headings() {
    assert_single_pages(&[
        (
            "document code page",
            r"{\rtf1\ansi\ansicpg1251 \'cf\'f0\'e8\'e2\'e5\'f2\par}".to_owned(),
            "Привет",
        ),
        (
            "font charsets",
            rtf(r"\pard caf\'e9 {\f1 \'e4\'e0} {\f2 \'82\'a0\'82\'a2} {\f3 \'b7 a}\par"),
            "café да あい • α",
        ),
        (
            "unicode escapes",
            rtf(
                r"\pard \u8220\'93quoted\u8221\'94 {\uc2\u12354\'82\'a0} \u-10179?\u-8704? \u8212\emdash x\par",
            ),
            "“quoted” あ 😀 —x",
        ),
        (
            "destinations that are not text",
            rtf(concat!(
                r"{\*\themedata 504b0304}{\*\datastore 0105}{\*\latentstyles\lsdstimax376 Normal;}",
                r"{\header \pard Running head\par}{\*\bkmkstart top}{\*\unknownthing secret}",
                r"\pard Body{\*\bkmkend top}{\v  hidden} text{\pict\wmetafile8\picw10 0100090000\bin4 }{}\}",
                r"{\*\pnseclvl1\pnucrm{\pntxta .}} done\par"
            )),
            "Body text done",
        ),
        (
            "outline levels",
            rtf(
                r"\pard\plain\s1\outlinelevel0\b\fs32 Scope\par\pard\plain\s2 Terms\par\pard\plain Body.\par",
            ),
            "# Scope\n\n## Terms\n\nBody.",
        ),
        (
            "title style",
            rtf(r"\pard\plain\s9 Agreement\par\pard\plain\s1 Parties\par\pard\plain Text.\par"),
            "# Agreement\n\n## Parties\n\nText.",
        ),
        (
            "long heading-styled paragraph",
            rtf(concat!(
                r"\pard\plain\s1 {\b 2. SUPPORT.} We may not provide support services for this software ",
                r"because it is offered as is.\par"
            )),
            "**2. SUPPORT.** We may not provide support services for this software because it is offered as is.",
        ),
        (
            "unicode style names and upr text",
            concat!(
                r"{\rtf1\ansi{\stylesheet{\ql Normal;}{\upr{\s2\outlinelevel1 Uberschrift 2;}{\*\ud{\s2\outlinelevel1 \u220?berschrift 2;}}}}",
                r"\pard\s2 Titel\par\pard Text {\upr{ansi}{\*\ud{\u8364?uro}}}.\par}"
            )
            .to_owned(),
            "## Titel\n\nText €uro.",
        ),
        (
            "large short paragraphs without styles",
            concat!(
                r"{\rtf1\ansi\ansicpg1252\cocoartf2709{\fonttbl\f0\fswiss\fcharset0 Helvetica;}",
                r"\pard\f0\b\fs36 Meeting Notes\b0\fs24 \par",
                r"\pard First paragraph of ordinary body text, long enough to set the body size.\par ",
                r"Second paragraph of ordinary body text.\par",
                r"\pard Check {\fs48 X} here\par}"
            )
            .to_owned(),
            "# Meeting Notes\n\nFirst paragraph of ordinary body text, long enough to set the body size.\n\nSecond paragraph of ordinary body text.\n\nCheck X here",
        ),
        (
            "bold italic and strikethrough",
            rtf(r"\pard A {\b bold} and {\i italic} {\strike old}{\ul under} {\b\i both}.\par"),
            "A **bold** and *italic* ~~old~~under **_both_**.",
        ),
        (
            "hyperlink fields",
            rtf(concat!(
                r#"\pard See {\field{\*\fldinst {HYPERLINK "https://www.uscourts.gov/forms"}}{\fldrslt {\ul\cf2 the forms}}} or "#,
                r#"{\field{\*\fldinst HYPERLINK \\l "_Toc1"}{\fldrslt Part 2}}.\par"#
            )),
            "See [the forms](https://www.uscourts.gov/forms) or Part 2.",
        ),
        (
            "image alternative text",
            rtf(concat!(
                r"\pard {\*\shppict{\pict{\*\picprop\shplid1025{\sp{\sn shapeType}{\sv 75}}{\sp{\sn wzDescription}{\sv Seal of the court}}}",
                r"\pngblip 89504e470d0a}}{\nonshppict{\pict\wmetafile8 0100}}",
                r"{\shp{\*\shpinst{\sp{\sn wzDescription}{\sv Map}}{\sp{\sn pib}{\sv {\pict\pngblip 8950}}}}{\shprslt {\pict\wmetafile8 01}}}",
                r"{\pict\jpegblip ffd8}\par"
            )),
            "![Seal of the court]()![Map]()",
        ),
        (
            "text boxes checkboxes and symbols",
            rtf(concat!(
                r"\pard Anchor{\shp{\*\shpinst{\sp{\sn shapeType}{\sv 202}}{\shptxt \pard Box text\par}}{\shprslt \pard Box text\par}}",
                r"{\shpgrp{\*\shpinst{\shp{\*\shpinst{\shptxt \pard Grouped\par}}}}}\par",
                r"\pard {\field{\*\fldinst { FORMCHECKBOX }{\*\formfield{\fftype1\ffres25\fftypetxt0\ffdefres1}}}{\fldrslt }} Yes ",
                r"{\field{\*\fldinst SYMBOL 168 \\f Wingdings}{\fldrslt }} No\par"
            )),
            "Anchor\n\nBox text\n\nGrouped\n\n☒ Yes ☐ No",
        ),
    ]);
}

#[test]
fn reads_lists() {
    assert_single_pages(&[
        (
            "list tables and list text",
            rtf(concat!(
                r"{\*\listtable{\list\listtemplateid1{\listlevel\levelnfc23{\leveltext\'01\u-3913 ?;}{\levelnumbers;}}",
                r"{\listlevel\levelnfc0{\leveltext\'02\'01.;}{\levelnumbers\'01;}}{\listname ;}\listid100}",
                r"{\list\listtemplateid2{\listlevel\levelnfc0{\leveltext\'02\'00.;}{\levelnumbers\'01;}}\listid200}}",
                r"{\*\listoverridetable{\listoverride\listid100\listoverridecount0\ls1}{\listoverride\listid200\listoverridecount0\ls2}}",
                r"{\listtext\pard\plain\f3 \u-3913\'b7\tab}\pard\ls1\ilvl0 Apples\par",
                r"{\listtext\pard\plain 1.\tab}\pard\ls1\ilvl1 Green\par",
                r"{\listtext\pard\plain\f3 \'b7\tab}\pard\ls1\ilvl0 Pears\par",
                r"\pard Between.\par",
                r"{\listtext 3.\tab}\pard\ls2 Third\par",
                r"{\listtext 4.\tab}\pard\ls2 Fourth\par"
            )),
            "- Apples\n  1. Green\n- Pears\n\nBetween.\n\n3. Third\n4. Fourth",
        ),
        (
            "textedit",
            concat!(
                r"{\rtf1\ansi\ansicpg1252\cocoartf2709{\fonttbl\f0\fswiss\fcharset0 Helvetica;}",
                r"{\*\listtable{\list\listtemplateid1\listhybrid{\listlevel\levelnfc23\levelnfcn23{\*\levelmarker \{disc\}}{\leveltext\leveltemplateid1\'01\uc0\u8226 ;}{\levelnumbers;}}{\listname ;}\listid1}}",
                r"{\*\listoverridetable{\listoverride\listid1\listoverridecount0\ls1}}",
                "\\pard\\tx220\\ls1\\ilvl0\\cf0 {\\listtext\t\\uc0\\u8226 \t}One\\\n{\\listtext\t\\uc0\\u8226 \t}Two\\\n\\pard Done}"
            )
            .to_owned(),
            "- One\n- Two\n\nDone",
        ),
        (
            "wordpad",
            concat!(
                r"{\rtf1\ansi\deff0{\fonttbl{\f0\fnil Calibri;}{\f1\fnil\fcharset2 Symbol;}}",
                r"{\*\generator Riched20 10.0.19041}\viewkind4\uc1 ",
                r"\pard{\pntext\f1\'B7\tab}{\*\pn\pnlvlblt\pnf1\pnindent0{\pntxtb\'B7}}\fi-720\li720\f0 Bullet\par",
                r"\pard{\pntext\f0 1.\tab}{\*\pn\pnlvlbody\pnf0\pnindent0\pnstart1\pndec{\pntxta.}}\fi-360\li720 Number\par",
                r"\pard Plain\par}"
            )
            .to_owned(),
            "- Bullet\n1. Number\n\nPlain",
        ),
        (
            "word 6",
            concat!(
                r"{\rtf1\ansi{\fonttbl{\f0 Helvetica;}}\pard{\pntext 1.\tab}{\*\pn\pnlvlbody\pndec{\pntxta .}}",
                r"\fi-360\li360 A\par Numbered\par List\par\pard Done.\par}"
            )
            .to_owned(),
            "1. A\n2. Numbered\n3. List\n\nDone.",
        ),
        (
            "nesting by indent and typed bullets",
            rtf(concat!(
                r"{\*\listtable{\list{\listlevel\levelnfc0}{\listlevel\levelnfc0}\listid1}{\list{\listlevel\levelnfc23}\listid2}}",
                r"{\*\listoverridetable{\listoverride\listid1\ls1}{\listoverride\listid2\ls2}}",
                r"{\listtext 1.\tab}\pard\ls1\ilvl1\li1080 a\par",
                r"{\listtext -\tab}\pard\ls2\li1440 aa\par",
                r"{\listtext 2.\tab}\pard\ls1\ilvl1\li1080 b\par",
                "\\pard Then:\\par\\pard \\'95\\tab Typed bullet\\par\\pard \\'95\\tab Another\\par"
            )),
            "1. a\n   - aa\n2. b\n\nThen:\n\n- Typed bullet\n- Another",
        ),
    ]);
}

fn row(cells: &[&str], edges: &str) -> String {
    let content: String = cells
        .iter()
        .map(|cell| format!(r"\pard\intbl {cell}\cell "))
        .collect();
    format!(r"\trowd\trgaph108\trleft-108{edges}{content}\row ")
}

#[test]
fn lays_tables_out_on_their_column_grid() {
    let three_columns = r"\cellx3000\cellx6000\cellx9000";
    let two_columns = r"\cellx1000\cellx9000";
    assert_single_pages(&[
        (
            "grid with a spanning cell",
            rtf(&[
                row(&["Name", "Role", "Phone"], three_columns),
                row(&["Ada", "Clerk", "555"], three_columns),
                row(&["Spans two", "1"], r"\cellx6000\cellx9000"),
                r"\pard After.\par".to_owned(),
            ]
            .concat()),
            "| Name | Role | Phone |\n| --- | --- | --- |\n| Ada | Clerk | 555 |\n| Spans two |  | 1 |\n\nAfter.",
        ),
        (
            "merged cells",
            rtf(&[
                row(&["Wide", ""], r"\clmgf\cellx3000\clmrg\cellx6000"),
                row(&["a", "b"], r"\cellx3000\cellx6000"),
            ]
            .concat()),
            "| Wide |  |\n| --- | --- |\n| a | b |",
        ),
        (
            "single cell box",
            rtf(&row(&["Boxed note"], r"\cellx9000")),
            "Boxed note",
        ),
        (
            "layout table",
            rtf(&[
                row(
                    &["", r"\pard\intbl\s1 Notice\par\pard\intbl Read this."],
                    two_columns,
                ),
                row(&["", ""], two_columns),
            ]
            .concat()),
            "# Notice\n\nRead this.",
        ),
        (
            "nested tables flatten into their cell",
            rtf(concat!(
                r"\trowd\cellx4000\cellx8000\pard\intbl Outer\cell ",
                r"\pard\intbl\itap2 in1\nestcell\pard\intbl\itap2 in2\nestcell",
                r"{\*\nesttableprops\trowd\cellx2000\cellx4000\nestrow}{\nonesttables\par}",
                r"\pard\intbl\itap2 in3\nestcell\pard\intbl\itap2 in4\nestcell",
                r"{\*\nesttableprops\trowd\cellx2000\cellx4000\nestrow}{\nonesttables\par}",
                r"\pard\intbl\itap1 tail\cell\pard\intbl{\trowd\cellx4000\cellx8000\row}",
                r"\pard Next.\par"
            )),
            "| Outer | in1 in2 in3 in4 tail |\n| --- | --- |\n\nNext.",
        ),
    ]);
}

#[test]
fn writes_footnotes_at_the_end_of_their_page_and_endnotes_at_the_end() {
    let body = concat!(
        r"\pard Claim{\super\chftn}{\footnote\pard\plain{\super\chftn} See {\i Smith}.\par} holds",
        r"{\super\chftn}{\footnote\ftnalt\pard\plain{\super\chftn} Later.\par}.\par",
        r"\pard Next\par\page\pard Second page\par"
    );
    assert_eq!(
        pages(&rtf(body)),
        [
            "Claim[^1] holds[^i].\n\nNext\n\n[^1]: See *Smith*.",
            "Second page\n\n[^i]: Later."
        ]
    );
    let table = concat!(
        r"\pard Intro\par\sect\sectd\trowd\cellx3000\cellx6000",
        r"\pard\intbl a{\super\chftn}{\footnote\pard In a cell.\par}\cell b\cell\row\pard After\par"
    );
    assert_eq!(
        pages(&rtf(table)),
        [
            "Intro",
            "| a[^1] | b |\n| --- | --- |\n\nAfter\n\n[^1]: In a cell."
        ]
    );
}

#[test]
fn splits_pages_at_explicit_breaks_and_selects_ranges() {
    let document = rtf(
        r"\pard One\par\page\pard Two\par\sect\sectd\sbknone\pard Still two\par\sect\sectd\pard Three\par",
    );
    assert_eq!(pages(&document), ["One", "Two\n\nStill two", "Three"]);
    let selected = parse_pages(&document, 2..=3).unwrap();
    assert_eq!(selected.total_pages, 3);
    assert_eq!(
        selected
            .pages
            .iter()
            .map(|page| page.number)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    let past_the_end = parse_pages(&document, 2..=4).unwrap();
    assert_eq!(past_the_end.pages.len(), 2);
    assert_eq!(
        parse_pages(&document, 4..=4),
        Err(ParseError::PageOutOfRange {
            page: 4,
            total_pages: 3
        })
    );
}

#[test]
fn survives_extreme_parameters() {
    let document = concat!(
        r"{\rtf1\ansicpg-5\uc255\u-2147483648 a\u99999999 b\fs99999999999 c\par",
        r"\trowd\trleft-2147483648\cellx2147483647\clvmrg\cellx-2147483648",
        r"\pard\intbl\itap255\ilvl-5\ls-1 x\nestcell\nestrow\cell\row",
        r"{\field{\*\fldinst SYMBOL 99999999999}{\fldrslt}}\'zz\bin-5 }"
    );
    assert!(parse(document.as_bytes(), ParseOptions::default()).is_ok());
}

#[test]
fn rejects_documents_beyond_the_safety_limits() {
    let deep = format!("{{\\rtf1 {}", "{".repeat(5000));
    assert_eq!(
        parse(deep.as_bytes(), ParseOptions::default()),
        Err(ParseError::TooLarge)
    );
    let mut wide = String::from(r"{\rtf1 \trowd");
    for edge in 1..=63 {
        wide.push_str(&format!(r"\cellx{edge}00"));
    }
    wide.push_str(&r"\pard\intbl x\cell\row ".repeat(70_000));
    wide.push('}');
    assert_eq!(
        parse(wide.as_bytes(), ParseOptions::default()),
        Err(ParseError::TooLarge)
    );
}
