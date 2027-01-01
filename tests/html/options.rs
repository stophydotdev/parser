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
        include_tags: vec!["div:hover".into()],
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(ARTICLE.as_bytes(), options),
        Err(ParseError::InvalidSelector {
            selector: "div:hover".into()
        })
    );
    let options = ParseOptions {
        exclude_tags: vec!["p >".into()],
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(ARTICLE.as_bytes(), options),
        Err(ParseError::InvalidSelector {
            selector: "p >".into()
        })
    );
}

#[test]
fn a_selected_heading_stays_without_text_below_it() {
    let html = "<html><body><h1>Title</h1><h2>Part</h2><p>Text</p><h2>End</h2></body></html>";
    let selected = |tags: &[&str]| {
        let options = ParseOptions {
            include_tags: tags.iter().map(|&tag| tag.to_owned()).collect(),
            ..ParseOptions::default()
        };
        markdown(html, options)
    };
    assert_eq!(selected(&["h1"]), "# Title");
    assert_eq!(selected(&["h1", "h2"]), "# Title\n\n## Part\n\n## End");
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

#[test]
fn content_type_names_the_charset_and_marks_a_web_page() {
    let sentence = "Съешь же ещё этих мягких французских булок, да выпей чаю.";
    let with_type = |bytes: &[u8], content_type: &str| {
        let options = ParseOptions {
            content_type: Some(content_type.into()),
            ..ParseOptions::default()
        };
        parse(bytes, options).unwrap().pages.remove(0).markdown
    };
    let mac = encoding_rs::Encoding::for_label(b"x-mac-cyrillic").unwrap();
    let mut page = b"<html><body><p>".to_vec();
    page.extend_from_slice(&mac.encode(sentence).0);
    let detected = parse(&page, ParseOptions::default()).unwrap();
    assert_ne!(detected.pages[0].markdown, sentence);
    assert_eq!(
        with_type(&page, "text/html; charset=x-mac-cyrillic"),
        sentence
    );

    let mut response =
        b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=x-mac-cyrillic\r\n\r\n".to_vec();
    response.extend_from_slice(&page);
    assert_eq!(with_type(&response, "text/html; charset=koi8-r"), sentence);

    let mut fragment = b"<p>".to_vec();
    fragment.extend_from_slice(&encoding_rs::WINDOWS_1251.encode(sentence).0);
    assert_eq!(Format::detect(&fragment), Some(Format::Xml));
    assert_eq!(
        with_type(&fragment, "text/html; charset=windows-1251"),
        sentence
    );
}
