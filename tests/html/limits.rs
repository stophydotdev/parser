use stophy_parser::{ParseError, ParseOptions, page_links, parse};

use super::markdown;

fn linked_page(base: &str, links: usize) -> String {
    format!(
        "<html><head><base href=\"https://e.com/{base}/\"></head><body><article><p>{}</p>\
         </article></body></html>",
        "word <a href=\"x\">x</a> word word word ".repeat(links)
    )
}

#[test]
fn a_long_base_over_many_links_leaves_them_as_written() {
    let html = linked_page(&"a".repeat(1 << 20), 10_000);
    let page = markdown(&html, ParseOptions::default());
    assert!(page.len() < html.len(), "{}", page.len());
    assert!(page.starts_with("word [x](x) word"), "{}", &page[..40]);
    assert_eq!(page_links(html.as_bytes(), None).unwrap(), ["x"]);
}

#[test]
fn a_long_base_over_a_few_links_still_resolves() {
    let base = "a".repeat(100 << 10);
    let page = markdown(&linked_page(&base, 3), ParseOptions::default());
    assert!(page.starts_with(&format!("word [x](https://e.com/{base}/x) word")));
}

#[test]
fn a_page_of_millions_of_tiny_elements_is_too_large() {
    let page = |elements: usize| format!("<html><body>{}text", "<i>".repeat(elements));
    assert_eq!(markdown(&page(100_000), ParseOptions::default()), "*text*");
    assert_eq!(
        parse(page(4_200_000).as_bytes(), ParseOptions::default()),
        Err(ParseError::TooLarge)
    );
}

#[test]
fn an_element_with_millions_of_attributes_is_too_large_for_selectors() {
    let page = format!("<html><body><div {}>text</div>", "a ".repeat(4_200_000));
    assert_eq!(markdown(&page, ParseOptions::default()), "text");
    let options = ParseOptions {
        include_tags: vec!["div".into()],
        ..ParseOptions::default()
    };
    assert_eq!(parse(page.as_bytes(), options), Err(ParseError::TooLarge));
}
