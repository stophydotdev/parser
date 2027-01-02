use stophy_parser::{ParseOptions, parse};

fn page(gzipped: &[u8], url: &str) -> String {
    let options = ParseOptions {
        base_url: Some(url.into()),
        ..ParseOptions::default()
    };
    let document = parse(gzipped, options).expect("page should convert");
    document.pages[0].markdown.clone()
}

fn in_order(markdown: &str, kept: &[&str]) {
    let mut from = 0;
    for line in kept {
        let at = markdown[from..]
            .find(line)
            .unwrap_or_else(|| panic!("{line:?} missing or out of order in:\n{markdown}"));
        from += at + line.len();
    }
}

#[test]
fn a_product_grid_keeps_every_item() {
    let books = page(
        include_bytes!("../fixtures/html/golden/toscrape-books.html.gz"),
        "https://books.toscrape.com/",
    );
    in_order(
        &books,
        &[
            "# All products",
            "[A Light in the ...](https://books.toscrape.com/catalogue/a-light-in-the-attic_1000/index.html)",
            "£51.77",
            "In stock",
            "[Tipping the Velvet]",
            "£53.74",
            "[It's Only the Himalayas]",
            "£45.17",
        ],
    );
    assert_eq!(books.matches("In stock").count(), 20, "{books}");
}

#[test]
fn wikipedia_keeps_section_headings_and_the_infobox_without_navigation() {
    let rust = page(
        include_bytes!("../fixtures/html/golden/wikipedia-rust.html.gz"),
        "https://en.wikipedia.org/wiki/Rust_(programming_language)",
    );
    in_order(
        &rust,
        &[
            "| Rust |",
            "| [Paradigms](https://en.wikipedia.org/wiki/Programming_paradigm)",
            "## History",
            "### 2006–2009: Early years",
            "### 2009–2012: Mozilla sponsorship",
            "## Syntax and features",
            "### Hello World program",
        ],
    );
    assert!(!rust.contains("[edit]"), "{rust}");
    assert!(!rust.contains("ChatZilla"), "{rust}");

    let turing = page(
        include_bytes!("../fixtures/html/golden/wikipedia-alan-turing.html.gz"),
        "https://en.wikipedia.org/wiki/Alan_Turing",
    );
    in_order(
        &turing,
        &[
            "| Born | Alan Mathison Turing",
            "## Early life and education",
            "## Career and research",
            "## Personal life",
            "## Death",
        ],
    );
}

#[test]
fn reference_pages_keep_the_synopsis_and_every_section() {
    let select = page(
        include_bytes!("../fixtures/html/golden/postgres-select.html.gz"),
        "https://www.postgresql.org/docs/current/sql-select.html",
    );
    in_order(
        &select,
        &[
            "## SELECT",
            "SELECT, TABLE, WITH — retrieve rows from a table or view",
            "## Synopsis",
            "```\n[ WITH [ RECURSIVE ] with_query [, ...] ]\nSELECT [ ALL | DISTINCT",
            "## Description",
            "## Parameters",
            "### `WITH` Clause",
            "### The Locking Clause",
            "### `TABLE` Command",
            "## Examples",
            "## Compatibility",
            "### Nonstandard Clauses",
        ],
    );
}

#[test]
fn a_heading_that_links_to_itself_keeps_its_text() {
    let chapter = page(
        include_bytes!("../fixtures/html/golden/rust-book-ownership.html.gz"),
        "https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html",
    );
    in_order(
        &chapter,
        &["## What Is Ownership?", "*Ownership* is a set of rules"],
    );
}

#[test]
fn a_page_of_quotes_keeps_its_title_and_each_quote_author_and_tag() {
    let quotes = page(
        include_bytes!("../fixtures/html/golden/toscrape-quotes.html.gz"),
        "https://quotes.toscrape.com/",
    );
    in_order(
        &quotes,
        &[
            "# [Quotes to Scrape](https://quotes.toscrape.com/)",
            "“The world as we have created it is a process of our thinking.",
            "by Albert Einstein [(about)](https://quotes.toscrape.com/author/Albert-Einstein)",
            "Tags: [change](https://quotes.toscrape.com/tag/change/page/1/)",
            "“A day without sunshine is like, you know, night.” by Steve Martin",
        ],
    );
    for left_out in ["Login", "Top Ten tags", "GoodReads", "Next"] {
        assert!(!quotes.contains(left_out), "{left_out} in {quotes}");
    }
}

#[test]
fn a_landing_page_whose_main_element_scores_highest_keeps_its_hero() {
    let home = page(
        include_bytes!("../fixtures/html/golden/deno-home.html.gz"),
        "https://deno.com/",
    );
    in_order(
        &home,
        &[
            "# Better, faster JavaScript",
            "Deno is a fast, open-source, fully Node-compatible JS runtime",
            "[Get started](https://docs.deno.com/runtime/)",
            "## Install Deno 2.9.9",
        ],
    );
    assert!(!home.contains("Skip to main content"), "{home}");
    assert!(!home.contains("All rights reserved"), "{home}");
}
