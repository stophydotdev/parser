use stophy_parser::{Format, OutputFormat, ParseError, ParseOptions, parse};

use super::{ARTICLE, markdown};

#[test]
fn without_only_main_content_navigation_and_footer_stay() {
    let options = ParseOptions {
        only_main_content: false,
        ..ParseOptions::default()
    };
    let page = markdown(ARTICLE, options);
    assert!(page.starts_with("- [Home](/)\n- [News](/news)"), "{page}");
    assert!(page.ends_with("Contact us for licensing."), "{page}");
    assert!(!page.contains("no</p>"));
}

#[test]
fn include_and_exclude_selectors_choose_what_converts() {
    let options = ParseOptions {
        include_tags: vec!["aside.related, #comments".into()],
        exclude_tags: vec!["h2, h3".into()],
        ..ParseOptions::default()
    };
    let document = parse(ARTICLE.as_bytes(), options).unwrap();
    assert_eq!(
        document.pages[0].markdown,
        "- [Snow in the hills](/a)\n- [Dry winter ends](/b)\n- [Reservoir levels](/c)\n\n\
         First! This is the best article I have read about the weather all week long."
    );
    assert_eq!(document.links.len(), 3);

    let options = ParseOptions {
        exclude_tags: vec![".article-body > figure".into()],
        ..ParseOptions::default()
    };
    let document = parse(ARTICLE.as_bytes(), options).unwrap();
    assert!(!document.pages[0].markdown.contains("rain.jpg"));
    assert!(document.images.is_empty());

    let options = ParseOptions {
        include_tags: vec!["div:first-child".into()],
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(ARTICLE.as_bytes(), options),
        Err(ParseError::InvalidSelector {
            selector: "div:first-child".into()
        })
    );
}

#[test]
fn cleaned_html_holds_the_same_content_as_the_markdown() {
    let options = ParseOptions {
        include_tags: vec!["figure".into()],
        formats: vec![OutputFormat::Html],
        base_url: Some("https://news.example/".into()),
        ..ParseOptions::default()
    };
    let document = parse(ARTICLE.as_bytes(), options).unwrap();
    assert_eq!(
        document.pages[0].html.as_deref(),
        Some(
            "<figure><img src=\"https://news.example/img/rain.jpg\" alt=\"Rain over the hills\">\
             <figcaption>Photo: Staff</figcaption></figure>"
        )
    );
}

#[test]
fn raw_html_is_the_page_as_sent_and_only_when_asked() {
    let raw = |formats| {
        parse(
            ARTICLE.as_bytes(),
            ParseOptions {
                formats,
                ..ParseOptions::default()
            },
        )
        .unwrap()
        .pages
        .remove(0)
    };
    let page = raw(vec![OutputFormat::Markdown, OutputFormat::RawHtml]);
    assert_eq!(page.raw_html.as_deref(), Some(ARTICLE));
    assert_eq!(page.html, None);
    assert_eq!(page.markdown, raw(Vec::new()).markdown);
    assert_eq!(raw(Vec::new()).raw_html, None);
}

#[test]
fn other_formats_leave_the_web_fields_empty() {
    let document = parse(
        b"a,b\n1,2\n",
        ParseOptions {
            input_format: Some(Format::Csv),
            ..ParseOptions::default()
        },
    )
    .unwrap();
    assert_eq!(document.metadata, stophy_parser::Metadata::default());
    assert!(document.links.is_empty() && document.images.is_empty());
}
