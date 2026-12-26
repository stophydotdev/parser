mod built;

use std::fmt::Write;
use std::io::Write as _;

use built::{Object, pdf};
use stophy_parser::{ParseOptions, parse};

const WIDTH: f32 = 5.0;

/// A page drawn by lines and text of one width a letter, in a font that maps codes to letters
/// by `map`.
struct Page {
    content: String,
    map: String,
}

impl Page {
    fn new() -> Self {
        Self {
            content: "0.5 w\n".into(),
            map: "1 beginbfrange\n<0000> <FFFF> <0000>\nendbfrange".into(),
        }
    }

    fn text(&mut self, x: f32, y: f32, text: &str) {
        let codes: String = text
            .encode_utf16()
            .map(|code| format!("{code:04X}"))
            .collect();
        writeln!(
            self.content,
            "BT /F1 10 Tf 1 0 0 1 {x} {y} Tm <{codes}> Tj ET"
        )
        .unwrap();
    }

    fn right(&mut self, x: f32, y: f32, text: &str) {
        self.text(x - text.chars().count() as f32 * WIDTH, y, text);
    }

    fn rule(&mut self, [x, y, to_x, to_y]: [f32; 4]) {
        writeln!(self.content, "{x} {y} m {to_x} {to_y} l S").unwrap();
    }

    fn grid(&mut self, xs: &[f32], ys: &[f32]) {
        let (left, right) = (xs[0], xs[xs.len() - 1]);
        let (top, bottom) = (ys[0], ys[ys.len() - 1]);
        for &x in xs {
            self.rule([x, top, x, bottom]);
        }
        for &y in ys {
            self.rule([left, y, right, y]);
        }
    }

    fn markdown(&self) -> String {
        let map = format!(
            "begincmap 1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n{}\nendcmap",
            self.map
        );
        let objects: [Object; 7] = [
            ("<< /Type /Catalog /Pages 2 0 R >>".into(), Vec::new()),
            (
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
                Vec::new(),
            ),
            (
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
                 /Resources << /Font << /F1 5 0 R >> >> >>"
                    .into(),
                Vec::new(),
            ),
            packed(self.content.as_bytes()),
            (
                "<< /Type /Font /Subtype /Type0 /BaseFont /Plain /Encoding /Identity-H \
                 /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>"
                    .into(),
                Vec::new(),
            ),
            (
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Plain /CIDSystemInfo \
                 << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /DW 500 >>"
                    .into(),
                Vec::new(),
            ),
            packed(map.as_bytes()),
        ];
        let document = parse(&pdf(&objects), ParseOptions::default()).unwrap();
        document.pages[0].markdown.clone()
    }
}

fn packed(data: &[u8]) -> Object {
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(data).unwrap();
    let packed = packed.finish().unwrap();
    (
        format!("<< /Filter /FlateDecode /Length {} >>", packed.len()),
        packed,
    )
}

/// The rows of every table, as their cells between bars.
fn rows(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter(|line| line.starts_with("<tr>"))
        .map(|line| {
            let cells = line.split("</td>").filter_map(|cell| cell.split_once('>'));
            let cells = cells
                .filter_map(|(_, cell)| Some(cell.rsplit_once('>').map_or(cell, |cell| cell.1)));
            let cells: Vec<&str> = cells.map(str::trim).collect();
            cells[..cells.len() - 1].join("|")
        })
        .collect()
}

#[test]
fn rows_without_rules_between_them_stay_whole() {
    let mut page = Page::new();
    page.grid(&[60.0, 260.0, 340.0, 420.0], &[700.0, 672.0, 600.0]);
    page.text(64.0, 688.0, "Account of the bank");
    page.text(64.0, 677.0, "in millions");
    page.right(336.0, 688.0, "This week");
    page.right(416.0, 688.0, "Last week");
    for (index, (label, now, before)) in [
        ("Reserve credit", "6,836,310", "- 14,522"),
        ("Securities held", "6,532,090", "+ 1,204"),
        ("Loans", "9,870", "0"),
        ("Other assets", "38,201", "- 811,006"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 660.0 - 14.0 * index as f32;
        page.text(64.0, y, label);
        page.right(336.0, y, now);
        page.right(416.0, y, before);
    }
    assert_eq!(
        rows(&page.markdown()),
        [
            "Account of the bank in millions|This week|Last week",
            "Reserve credit|6,836,310|- 14,522",
            "Securities held|6,532,090|+ 1,204",
            "Loans|9,870|0",
            "Other assets|38,201|- 811,006",
        ]
    );
}

#[test]
fn a_wrapped_cell_stays_one_cell() {
    let mut page = Page::new();
    page.grid(&[60.0, 260.0, 340.0], &[700.0, 684.0, 656.0, 640.0]);
    page.text(64.0, 689.0, "Item");
    page.text(264.0, 689.0, "Total");
    page.text(64.0, 673.0, "A label that runs over");
    page.text(64.0, 661.0, "two lines");
    page.right(336.0, 667.0, "12.5");
    page.text(64.0, 645.0, "Short");
    page.right(336.0, 645.0, "3");
    assert_eq!(
        rows(&page.markdown()),
        [
            "Item|Total",
            "A label that runs over two lines|12.5",
            "Short|3"
        ]
    );
}

#[test]
fn numbers_side_by_side_in_a_ruled_column_get_cells_of_their_own() {
    let mut page = Page::new();
    page.grid(&[60.0, 260.0, 360.0], &[700.0, 684.0, 610.0]);
    page.text(64.0, 689.0, "If the wage is");
    page.text(264.0, 689.0, "Then withhold");
    for index in 0..5 {
        let y = 672.0 - 13.0 * index as f32;
        page.right(130.0, y, &format!("${}00", index + 1));
        page.right(210.0, y, &format!("${}00", index + 2));
        page.right(320.0, y, &format!("{index}2%"));
    }
    let rows = rows(&page.markdown());
    assert_eq!(rows[0], "If the wage is|Then withhold");
    assert_eq!(rows[1..3], ["$100|$200|02%", "$200|$300|12%"]);
    assert_eq!(rows.len(), 6);
}

#[test]
fn text_beside_the_ruled_boxes_of_a_form_is_in_their_rows() {
    let mut page = Page::new();
    let ys: Vec<f32> = (0..=8).map(|row| 700.0 - 14.0 * row as f32).collect();
    page.grid(&[400.0, 430.0, 500.0], &ys);
    page.rule([60.0, 700.0, 400.0, 700.0]);
    page.rule([60.0, 588.0, 400.0, 588.0]);
    page.rule([60.0, 700.0, 60.0, 588.0]);
    for line in 1..=8 {
        let y = 704.0 - 14.0 * line as f32 - 14.0 + 10.0;
        page.text(
            64.0,
            y,
            &format!("Amount of the income of kind {line} from the form"),
        );
        page.text(405.0, y, &format!("{line}a"));
    }
    let rows = rows(&page.markdown());
    assert_eq!(rows.len(), 8, "{rows:?}");
    assert!(rows[2].starts_with("Amount of the income of kind 3 from the form|3a"));
}

#[test]
fn a_hebrew_table_reads_from_the_right() {
    let mut page = Page::new();
    page.grid(&[60.0, 160.0, 260.0, 400.0], &[700.0, 684.0, 668.0, 652.0]);
    for (row, cells) in [
        ["2023", "2024", "םש"],
        ["15", "20", "תוסנכה"],
        ["7", "9", "םיח רכש"],
    ]
    .into_iter()
    .enumerate()
    {
        let y = 689.0 - 16.0 * row as f32;
        for (cell, right) in cells.into_iter().zip([156.0, 256.0, 396.0]) {
            page.right(right, y, cell);
        }
    }
    assert_eq!(
        rows(&page.markdown()),
        ["שם|2024|2023", "הכנסות|20|15", "שכר חים|9|7"]
    );
}

#[test]
fn hebrew_lines_read_from_the_right_with_their_numbers_from_the_left() {
    let mut page = Page::new();
    page.right(400.0, 700.0, ".תואבה םינשב PDF files 2024 תנשב");
    page.right(400.0, 686.0, "ףוסה דע אוה ךכו");
    assert_eq!(
        page.markdown()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        "בשנת PDF files 2024 בשנים הבאות. וכך הוא עד הסוף"
    );
}

#[test]
fn two_columns_of_prose_are_not_a_table() {
    let mut page = Page::new();
    for line in 0..12 {
        let y = 700.0 - 12.0 * line as f32;
        page.text(60.0, y, "the words of the left column run on and");
        page.text(320.0, y, "while those of the right one in 2024 do");
    }
    let markdown = page.markdown();
    assert!(!markdown.contains("<table>"), "{markdown}");
    assert!(markdown.find("right one") > markdown.rfind("left column"));
}

#[test]
fn text_of_a_long_page_stays_where_it_is_when_a_line_breaks_amid_numbers() {
    let mut page = Page::new();
    let mut number = 1_u32;
    while page.content.len() < 300_000 {
        number = number.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        writeln!(page.content, "q 1 0 0 1 {} 0 cm Q", number >> 16).unwrap();
    }
    for row in 0..5 {
        let y = 700 - 14 * row;
        for (cell, x) in [60, 200, 300].into_iter().enumerate() {
            let text = match cell {
                0 => format!("Item {row}"),
                _ => format!("{cell}{row}.5"),
            };
            let codes: String = text.bytes().map(|byte| format!("{byte:04X}")).collect();
            write!(
                page.content,
                "q 1 0 0 1 {x}\n{y} cm /P << /MCID {row}{cell} >> BDC BT /F1 10 Tf <{codes}> Tj ET EMC Q "
            )
            .unwrap();
        }
    }
    assert_eq!(
        rows(&page.markdown()),
        [
            "Item 0|10.5|20.5",
            "Item 1|11.5|21.5",
            "Item 2|12.5|22.5",
            "Item 3|13.5|23.5",
            "Item 4|14.5|24.5"
        ]
    );
}

#[test]
fn a_character_list_over_several_lines_is_read_whole() {
    let mut page = Page::new();
    page.map =
        "1 beginbfrange\n<0001> <0005> [<0044><0061>\n<0074><0069><0073>]\nendbfrange".into();
    writeln!(
        page.content,
        "BT /F1 10 Tf 60 700 Td <000100020003000200040005> Tj ET"
    )
    .unwrap();
    assert_eq!(page.markdown().trim(), "Datais");
}
