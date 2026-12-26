use std::fs;
use std::path::Path;

use stophy_parser::{ParseOptions, Render, parse};

/// Checks every page in a folder of `tests/fixtures/html/pages`, whose README describes the
/// expectations in each page's first comment.
fn check(folder: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/html/pages")
        .join(folder);
    let mut wrong = Vec::new();
    let mut pages = 0;
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let html = fs::read_to_string(&path).unwrap();
        let (_, rest) = html.split_once("<!--\n").unwrap();
        let (expected, _) = rest.split_once("-->").unwrap();
        let url = expected.lines().find_map(|line| line.strip_prefix("url "));
        let options = ParseOptions {
            base_url: url.map(str::to_owned),
            ..ParseOptions::default()
        };
        let markdown = parse(html.as_bytes(), options).unwrap().pages[0]
            .markdown
            .clone();
        pages += 1;
        for line in failures(expected, &markdown) {
            wrong.push(format!("{}: {line}", path.display()));
        }
    }
    assert!(pages > 10);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn failures<'a>(expected: &'a str, markdown: &str) -> Vec<&'a str> {
    let mut from = 0;
    expected
        .lines()
        .filter(|line| {
            if let Some(kept) = line.strip_prefix("+ ") {
                let title = kept.starts_with("# ");
                let count = markdown
                    .lines()
                    .filter(|line| line.starts_with(kept))
                    .count();
                let found = markdown[from..].find(kept);
                from += found.map_or(0, |at| at + kept.len());
                found.is_none() || (title && count != 1)
            } else if let Some(left_out) = line.strip_prefix("- ") {
                markdown.contains(left_out)
            } else {
                *line == "empty" && !markdown.is_empty()
            }
        })
        .collect()
}

#[test]
fn pages_to_work_on_keep_what_a_reader_expects() {
    check("work");
}

#[test]
fn held_out_pages_keep_what_a_reader_expects() {
    check("held-out");
}

#[test]
fn a_page_with_only_a_cookie_notice_is_empty_and_needs_a_browser() {
    let html = include_str!("../fixtures/html/pages/work/only-a-cookie-notice.html");
    let document = parse(html.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.pages[0].markdown, "");
    assert_eq!(document.pages[0].render, Render::Needed);
    let whole = ParseOptions {
        only_main_content: false,
        ..ParseOptions::default()
    };
    let document = parse(html.as_bytes(), whole).unwrap();
    assert!(document.pages[0].markdown.contains("uses cookies"));
}
