use stophy_parser::{Format, ParseError, ParseOptions, parse};

const FONTS: &str = r"{\fonttbl{\f0\froman\fcharset0 Times New Roman;}{\f1\fswiss\fcharset204 Arial;}{\f2\fnil\fcharset128 MS Mincho;}{\f3\fnil\fcharset2 Symbol;}{\f4\fmodern\fcharset0 Courier New;}}";

/// Wraps body content in a Word-like document with a font table and heading styles.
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

fn markdown(body: &str) -> String {
    pages(&rtf(body)).join("\n\n")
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
fn decodes_code_pages_font_charsets_and_unicode() {
    assert_eq!(
        pages(r"{\rtf1\ansi\ansicpg1251 \'cf\'f0\'e8\'e2\'e5\'f2\par}"),
        ["Привет"]
    );
    assert_eq!(
        markdown(r"\pard caf\'e9 {\f1 \'e4\'e0} {\f2 \'82\'a0\'82\'a2} {\f3 \'b7 a}\par"),
        "café да あい • α"
    );
    assert_eq!(
        markdown(
            r"\pard \u8220\'93quoted\u8221\'94 {\uc2\u12354\'82\'a0} \u-10179?\u-8704? \u8212\emdash x\par"
        ),
        "“quoted” あ 😀 —x"
    );
}

#[test]
fn skips_destinations_that_are_not_text() {
    let body = concat!(
        r"{\*\themedata 504b0304}{\*\datastore 0105}{\*\latentstyles\lsdstimax376 Normal;}",
        r"{\header \pard Running head\par}{\*\bkmkstart top}{\*\unknownthing secret}",
        r"\pard Body{\*\bkmkend top}{\v  hidden} text{\pict\wmetafile8\picw10 0100090000\bin4 }{}\}",
        r"{\*\pnseclvl1\pnucrm{\pntxta .}} done\par"
    );
    assert_eq!(markdown(body), "Body text done");
}

#[test]
fn reads_headings_from_outline_levels_and_style_names() {
    assert_eq!(
        markdown(
            r"\pard\plain\s1\outlinelevel0\b\fs32 Scope\par\pard\plain\s2 Terms\par\pard\plain Body.\par"
        ),
        "# Scope\n\n## Terms\n\nBody."
    );
    assert_eq!(
        markdown(r"\pard\plain\s9 Agreement\par\pard\plain\s1 Parties\par\pard\plain Text.\par"),
        "# Agreement\n\n## Parties\n\nText."
    );
    assert_eq!(
        markdown(concat!(
            r"\pard\plain\s1 {\b 2. SUPPORT.} We may not provide support services for this software ",
            r"because it is offered as is.\par"
        )),
        "**2. SUPPORT.** We may not provide support services for this software because it is offered as is."
    );
}

#[test]
fn reads_unicode_style_names_and_text_from_upr_groups() {
    let document = concat!(
        r"{\rtf1\ansi{\stylesheet{\ql Normal;}{\upr{\s2\outlinelevel1 Uberschrift 2;}{\*\ud{\s2\outlinelevel1 \u220?berschrift 2;}}}}",
        r"\pard\s2 Titel\par\pard Text {\upr{ansi}{\*\ud{\u8364?uro}}}.\par}"
    );
    assert_eq!(pages(document), ["## Titel\n\nText €uro."]);
}

#[test]
fn promotes_large_short_paragraphs_when_there_are_no_styles() {
    let document = concat!(
        r"{\rtf1\ansi\ansicpg1252\cocoartf2709{\fonttbl\f0\fswiss\fcharset0 Helvetica;}",
        r"\pard\f0\b\fs36 Meeting Notes\b0\fs24 \par",
        r"\pard First paragraph of ordinary body text, long enough to set the body size.\par ",
        r"Second paragraph of ordinary body text.\par",
        r"\pard Check {\fs48 X} here\par}"
    );
    assert_eq!(
        pages(document),
        [
            "# Meeting Notes\n\nFirst paragraph of ordinary body text, long enough to set the body size.\n\nSecond paragraph of ordinary body text.\n\nCheck X here"
        ]
    );
}

#[test]
fn keeps_bold_italic_and_strikethrough_runs() {
    assert_eq!(
        markdown(r"\pard A {\b bold} and {\i italic} {\strike old}{\ul under} {\b\i both}.\par"),
        "A **bold** and *italic* ~~old~~under **_both_**."
    );
}

#[test]
fn links_hyperlink_fields() {
    assert_eq!(
        markdown(concat!(
            r#"\pard See {\field{\*\fldinst {HYPERLINK "https://www.uscourts.gov/forms"}}{\fldrslt {\ul\cf2 the forms}}} or "#,
            r#"{\field{\*\fldinst HYPERLINK \\l "_Toc1"}{\fldrslt Part 2}}.\par"#
        )),
        "See [the forms](https://www.uscourts.gov/forms) or Part 2."
    );
}

#[test]
fn reads_lists_from_list_tables_and_list_text() {
    let tables = concat!(
        r"{\*\listtable{\list\listtemplateid1{\listlevel\levelnfc23{\leveltext\'01\u-3913 ?;}{\levelnumbers;}}",
        r"{\listlevel\levelnfc0{\leveltext\'02\'01.;}{\levelnumbers\'01;}}{\listname ;}\listid100}",
        r"{\list\listtemplateid2{\listlevel\levelnfc0{\leveltext\'02\'00.;}{\levelnumbers\'01;}}\listid200}}",
        r"{\*\listoverridetable{\listoverride\listid100\listoverridecount0\ls1}{\listoverride\listid200\listoverridecount0\ls2}}"
    );
    let body = concat!(
        r"{\listtext\pard\plain\f3 \u-3913\'b7\tab}\pard\ls1\ilvl0 Apples\par",
        r"{\listtext\pard\plain 1.\tab}\pard\ls1\ilvl1 Green\par",
        r"{\listtext\pard\plain\f3 \'b7\tab}\pard\ls1\ilvl0 Pears\par",
        r"\pard Between.\par",
        r"{\listtext 3.\tab}\pard\ls2 Third\par",
        r"{\listtext 4.\tab}\pard\ls2 Fourth\par"
    );
    assert_eq!(
        markdown(&format!("{tables}{body}")),
        "- Apples\n  1. Green\n- Pears\n\nBetween.\n\n3. Third\n4. Fourth"
    );
}

#[test]
fn reads_textedit_and_wordpad_lists() {
    let textedit = concat!(
        r"{\rtf1\ansi\ansicpg1252\cocoartf2709{\fonttbl\f0\fswiss\fcharset0 Helvetica;}",
        r"{\*\listtable{\list\listtemplateid1\listhybrid{\listlevel\levelnfc23\levelnfcn23{\*\levelmarker \{disc\}}{\leveltext\leveltemplateid1\'01\uc0\u8226 ;}{\levelnumbers;}}{\listname ;}\listid1}}",
        r"{\*\listoverridetable{\listoverride\listid1\listoverridecount0\ls1}}",
        "\\pard\\tx220\\ls1\\ilvl0\\cf0 {\\listtext\t\\uc0\\u8226 \t}One\\\n{\\listtext\t\\uc0\\u8226 \t}Two\\\n\\pard Done}"
    );
    assert_eq!(pages(textedit), ["- One\n- Two\n\nDone"]);
    let wordpad = concat!(
        r"{\rtf1\ansi\deff0{\fonttbl{\f0\fnil Calibri;}{\f1\fnil\fcharset2 Symbol;}}",
        r"{\*\generator Riched20 10.0.19041}\viewkind4\uc1 ",
        r"\pard{\pntext\f1\'B7\tab}{\*\pn\pnlvlblt\pnf1\pnindent0{\pntxtb\'B7}}\fi-720\li720\f0 Bullet\par",
        r"\pard{\pntext\f0 1.\tab}{\*\pn\pnlvlbody\pnf0\pnindent0\pnstart1\pndec{\pntxta.}}\fi-360\li720 Number\par",
        r"\pard Plain\par}"
    );
    assert_eq!(pages(wordpad), ["- Bullet\n1. Number\n\nPlain"]);
    let word6 = concat!(
        r"{\rtf1\ansi{\fonttbl{\f0 Helvetica;}}\pard{\pntext 1.\tab}{\*\pn\pnlvlbody\pndec{\pntxta .}}",
        r"\fi-360\li360 A\par Numbered\par List\par\pard Done.\par}"
    );
    assert_eq!(pages(word6), ["1. A\n2. Numbered\n3. List\n\nDone."]);
}

#[test]
fn nests_list_items_by_indent_and_reads_typed_bullets() {
    let tables = concat!(
        r"{\*\listtable{\list{\listlevel\levelnfc0}{\listlevel\levelnfc0}\listid1}{\list{\listlevel\levelnfc23}\listid2}}",
        r"{\*\listoverridetable{\listoverride\listid1\ls1}{\listoverride\listid2\ls2}}"
    );
    let body = concat!(
        r"{\listtext 1.\tab}\pard\ls1\ilvl1\li1080 a\par",
        r"{\listtext -\tab}\pard\ls2\li1440 aa\par",
        r"{\listtext 2.\tab}\pard\ls1\ilvl1\li1080 b\par",
        "\\pard Then:\\par\\pard \\'95\\tab Typed bullet\\par\\pard \\'95\\tab Another\\par"
    );
    assert_eq!(
        markdown(&format!("{tables}{body}")),
        "1. a\n   - aa\n2. b\n\nThen:\n\n- Typed bullet\n- Another"
    );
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
    let body = [
        row(
            &["Name", "Role", "Phone"],
            r"\cellx3000\cellx6000\cellx9000",
        ),
        row(&["Ada", "Clerk", "555"], r"\cellx3000\cellx6000\cellx9000"),
        row(&["Spans two", "1"], r"\cellx6000\cellx9000"),
        r"\pard After.\par".to_owned(),
    ]
    .concat();
    assert_eq!(
        markdown(&body),
        "| Name | Role | Phone |\n| --- | --- | --- |\n| Ada | Clerk | 555 |\n| Spans two |  | 1 |\n\nAfter."
    );
    let merged = [
        row(&["Wide", ""], r"\clmgf\cellx3000\clmrg\cellx6000"),
        row(&["a", "b"], r"\cellx3000\cellx6000"),
    ]
    .concat();
    assert_eq!(markdown(&merged), "| Wide |  |\n| --- | --- |\n| a | b |");
    assert_eq!(markdown(&row(&["Boxed note"], r"\cellx9000")), "Boxed note");
    let layout = [
        row(
            &["", r"\pard\intbl\s1 Notice\par\pard\intbl Read this."],
            r"\cellx1000\cellx9000",
        ),
        row(&["", ""], r"\cellx1000\cellx9000"),
    ]
    .concat();
    assert_eq!(markdown(&layout), "# Notice\n\nRead this.");
}

#[test]
fn flattens_nested_tables_into_their_cell() {
    let body = concat!(
        r"\trowd\cellx4000\cellx8000\pard\intbl Outer\cell ",
        r"\pard\intbl\itap2 in1\nestcell\pard\intbl\itap2 in2\nestcell",
        r"{\*\nesttableprops\trowd\cellx2000\cellx4000\nestrow}{\nonesttables\par}",
        r"\pard\intbl\itap2 in3\nestcell\pard\intbl\itap2 in4\nestcell",
        r"{\*\nesttableprops\trowd\cellx2000\cellx4000\nestrow}{\nonesttables\par}",
        r"\pard\intbl\itap1 tail\cell\pard\intbl{\trowd\cellx4000\cellx8000\row}",
        r"\pard Next.\par"
    );
    assert_eq!(
        markdown(body),
        "| Outer | in1 in2 in3 in4 tail |\n| --- | --- |\n\nNext."
    );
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
fn describes_images_by_their_alternative_text() {
    let body = concat!(
        r"\pard {\*\shppict{\pict{\*\picprop\shplid1025{\sp{\sn shapeType}{\sv 75}}{\sp{\sn wzDescription}{\sv Seal of the court}}}",
        r"\pngblip 89504e470d0a}}{\nonshppict{\pict\wmetafile8 0100}}",
        r"{\shp{\*\shpinst{\sp{\sn wzDescription}{\sv Map}}{\sp{\sn pib}{\sv {\pict\pngblip 8950}}}}{\shprslt {\pict\wmetafile8 01}}}",
        r"{\pict\jpegblip ffd8}\par"
    );
    assert_eq!(markdown(body), "![Seal of the court]()![Map]()");
}

#[test]
fn reads_text_boxes_checkboxes_and_symbols() {
    let body = concat!(
        r"\pard Anchor{\shp{\*\shpinst{\sp{\sn shapeType}{\sv 202}}{\shptxt \pard Box text\par}}{\shprslt \pard Box text\par}}",
        r"{\shpgrp{\*\shpinst{\shp{\*\shpinst{\shptxt \pard Grouped\par}}}}}\par",
        r"\pard {\field{\*\fldinst { FORMCHECKBOX }{\*\formfield{\fftype1\ffres25\fftypetxt0\ffdefres1}}}{\fldrslt }} Yes ",
        r"{\field{\*\fldinst SYMBOL 168 \\f Wingdings}{\fldrslt }} No\par"
    );
    assert_eq!(
        markdown(body),
        "Anchor\n\nBox text\n\nGrouped\n\n☒ Yes ☐ No"
    );
}

#[test]
fn splits_pages_at_explicit_breaks_and_selects_ranges() {
    let document = rtf(
        r"\pard One\par\page\pard Two\par\sect\sectd\sbknone\pard Still two\par\sect\sectd\pard Three\par",
    );
    assert_eq!(pages(&document), ["One", "Two\n\nStill two", "Three"]);
    let selected = parse(
        document.as_bytes(),
        ParseOptions {
            pages: Some(2..=3),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(selected.total_pages, 3);
    assert_eq!(
        selected
            .pages
            .iter()
            .map(|page| page.number)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    let past_the_end = parse(
        document.as_bytes(),
        ParseOptions {
            pages: Some(2..=4),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(past_the_end.pages.len(), 2);
    assert_eq!(
        parse(
            document.as_bytes(),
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
