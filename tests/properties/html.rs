//! Web pages keep their article (#80, #84, #98) and stay linear in size (#89).

use proptest::prelude::*;
use stophy_parser::{Format, ParseError, ParseOptions, parse};

use super::{as_format, in_order, markdown, parsed};

fn word() -> impl Strategy<Value = String> {
    "[a-z]{3,9}"
}

fn sentence(words: std::ops::Range<usize>) -> impl Strategy<Value = String> {
    prop::collection::vec(word(), words).prop_map(|words| {
        let mut text = words.join(" ");
        text[..1].make_ascii_uppercase();
        text.push('.');
        text
    })
}

#[derive(Clone, Debug)]
struct Section {
    heading: String,
    paragraphs: Vec<String>,
    table: Option<Vec<Vec<String>>>,
}

fn section() -> impl Strategy<Value = Section> {
    (
        sentence(2..5),
        prop::collection::vec(sentence(25..45), 1..4),
        prop::option::of((2..5usize, 1..6usize).prop_flat_map(|(columns, rows)| {
            prop::collection::vec(prop::collection::vec(word(), columns), rows + 1)
        })),
    )
        .prop_map(|(heading, paragraphs, table)| Section {
            heading,
            paragraphs,
            table,
        })
}

fn table_html(rows: &[Vec<String>]) -> String {
    let mut html = String::from("<table><thead><tr>");
    for cell in &rows[0] {
        html.push_str(&format!("<th>{cell}</th>"));
    }
    html.push_str("</tr></thead><tbody>");
    for row in &rows[1..] {
        html.push_str("<tr>");
        for cell in row {
            html.push_str(&format!("<td>{cell}</td>"));
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
    html
}

const WRAPPERS: [(&str, &str); 4] = [
    ("<article>", "</article>"),
    ("<main>", "</main>"),
    ("<main><article>", "</article></main>"),
    ("<div class=\"post-content\">", "</div>"),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn an_article_keeps_its_headings_paragraphs_and_tables_in_order(
        sections in prop::collection::vec(section(), 1..5),
        wrapper in 0..WRAPPERS.len(),
    ) {
        let (open, close) = WRAPPERS[wrapper];
        let mut body = String::new();
        let mut expected = Vec::new();
        for (index, section) in sections.iter().enumerate() {
            let heading = format!("{} {index}", section.heading);
            body.push_str(&format!("<section><h2>{heading}</h2>"));
            expected.push(format!("## {heading}"));
            for paragraph in &section.paragraphs {
                body.push_str(&format!("<p>{paragraph}</p>"));
                expected.push(paragraph.clone());
            }
            if let Some(rows) = &section.table {
                body.push_str(&table_html(rows));
                expected.extend(rows.iter().map(|row| format!("| {} |", row.join(" | "))));
            }
            body.push_str("</section>");
        }
        let html = format!(
            "<!doctype html><html><head><title>Site</title></head><body>\
             <nav><ul><li><a href=\"/\">Home</a></li><li><a href=\"/a\">About</a></li></ul></nav>\
             {open}{body}{close}<footer><p>Copyright notice.</p></footer></body></html>"
        );
        let page = markdown(&parsed(html.as_bytes(), as_format(Format::Html)));
        prop_assert!(in_order(&page, &expected), "{page}");
    }

    #[test]
    fn output_stays_linear_in_the_input(
        base in 0..200_000usize,
        links in 0..3_000usize,
        tags in 0..20_000usize,
        nesting in 0..20_000usize,
    ) {
        let html = format!(
            "<html><head><base href=\"https://e.com/{}/\"></head><body><article>{}{}<p>{}</p>\
             </article></body></html>",
            "a".repeat(base),
            "<div><span>".repeat(nesting),
            "<i>".repeat(tags),
            "word <a href=\"x\">x</a> word word ".repeat(links),
        );
        let options = ParseOptions {
            base_url: Some("https://e.com/".into()),
            ..as_format(Format::Html)
        };
        match parse(html.as_bytes(), options) {
            Ok(document) => {
                let page = markdown(&document);
                prop_assert!(page.len() <= 4 * html.len() + 1024, "{} from {}", page.len(), html.len());
            }
            Err(error) => prop_assert_eq!(error, ParseError::TooLarge),
        }
    }
}
