use stophy_parser::{
    AttributeQuery, Attributes, Images, ParseError, ParseOptions, Render, page_links, parse,
};

const APP_SHELL: &str = include_str!("../fixtures/html/app-shell.html");
const ARTICLE_IN_JSON_LD: &str = include_str!("../fixtures/html/article-in-json-ld.html");
const GALLERY: &str = include_str!("../fixtures/html/gallery.html");

#[test]
fn a_javascript_shell_needs_a_browser() {
    let document = parse(APP_SHELL.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.pages[0].render, Render::Needed);
    assert_eq!(document.pages[0].markdown, "Loading…");

    let document = parse(GALLERY.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.pages[0].render, Render::NotNeeded);
}

#[test]
fn an_empty_page_recovers_its_article_from_json_ld() {
    let document = parse(ARTICLE_IN_JSON_LD.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.pages[0].render, Render::NotNeeded);
    assert_eq!(
        document.pages[0].markdown,
        "# Bridge reopens after repairs\n\n\
         The Elm Street bridge reopened on Monday after eight months of repairs.\n\n\
         Crews replaced the deck and repainted the steel, the city said."
    );
}

#[test]
fn a_recovered_article_follows_the_image_and_html_options() {
    let page = r#"<html><head><script type="application/ld+json">
        {"@type":"Article","articleBody":"<p>Text <img src=\"photo.png\" alt=\"Photo\"></p><p>More</p>"}
        </script><script src="app.js"></script></head><body><div hidden>Placeholder</div></body></html>"#;
    let options = ParseOptions {
        images: Images::Omit,
        formats: vec![stophy_parser::OutputFormat::Html],
        ..ParseOptions::default()
    };
    let document = parse(page.as_bytes(), options).unwrap();
    assert_eq!(document.pages[0].markdown, "Text\n\nMore");
    let html = document.pages[0].html.as_deref().unwrap();
    assert!(html.contains("<p>More</p>"), "{html}");
    assert_eq!(document.pages[0].render, Render::NotNeeded);
}

#[test]
fn hidden_text_does_not_hide_a_javascript_shell() {
    let page = "<body><div hidden>Placeholder</div><script src=app.js></script></body>";
    let document = parse(page.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.pages[0].render, Render::Needed);
}

#[test]
fn images_link_inline_or_omit() {
    let images = |images| {
        let options = ParseOptions {
            images,
            ..ParseOptions::default()
        };
        let document = parse(GALLERY.as_bytes(), options).unwrap();
        let urls: Vec<String> = document.images.into_iter().map(|image| image.url).collect();
        (document.pages[0].markdown.clone(), urls)
    };
    let (markdown, urls) = images(Images::Link);
    assert_eq!(
        urls,
        [
            "https://birds.example/guide/img/robin-lazy.jpg",
            "https://birds.example/guide/img/wren-1200.jpg",
        ]
    );
    assert!(!markdown.contains("data:"), "{markdown}");

    let (markdown, urls) = images(Images::Inline);
    assert_eq!(urls.len(), 3);
    assert!(
        markdown.contains("![Sketch of a tit](data:image/png;base64,iVBORw0KGgo=)"),
        "{markdown}"
    );

    let (markdown, urls) = images(Images::Omit);
    assert!(urls.is_empty());
    assert!(!markdown.contains("!["), "{markdown}");
    assert!(markdown.contains("Most gardens see a robin"));
}

#[test]
fn attributes_come_from_the_converted_content() {
    let query = |selector: &str, attribute: &str| AttributeQuery {
        selector: selector.into(),
        attribute: attribute.into(),
    };
    let options = ParseOptions {
        attributes: vec![
            query("a.download", "href"),
            query("a[data-size]", "DATA-SIZE"),
            query("footer a", "href"),
        ],
        ..ParseOptions::default()
    };
    let document = parse(GALLERY.as_bytes(), options).unwrap();
    assert_eq!(
        document.attributes,
        [
            Attributes {
                selector: "a.download".into(),
                attribute: "href".into(),
                values: vec!["robin.pdf".into(), "blackbird.pdf".into()],
            },
            Attributes {
                selector: "a[data-size]".into(),
                attribute: "DATA-SIZE".into(),
                values: vec!["2 MB".into(), "1 MB".into()],
            },
            Attributes {
                selector: "footer a".into(),
                attribute: "href".into(),
                values: Vec::new(),
            },
        ]
    );

    let options = ParseOptions {
        only_main_content: false,
        attributes: vec![query("a", "href")],
        ..ParseOptions::default()
    };
    let page =
        "<html><p><a href='/shown'>Shown</a></p><div hidden><a href='/draft'>Draft</a></div>";
    let document = parse(page.as_bytes(), options).unwrap();
    assert_eq!(document.attributes[0].values, ["/shown"]);

    let options = ParseOptions {
        attributes: vec![query("a:hover", "href")],
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(GALLERY.as_bytes(), options).unwrap_err(),
        ParseError::InvalidSelector {
            selector: "a:hover".into()
        }
    );
}

#[test]
fn page_links_cover_the_whole_page() {
    assert_eq!(
        page_links(
            GALLERY.as_bytes(),
            Some("https://birds.example/guide/index.html")
        )
        .unwrap(),
        [
            "https://birds.example/",
            "https://birds.example/about",
            "https://birds.example/guide/robin.pdf",
            "https://birds.example/guide/blackbird.pdf",
            "https://birds.example/privacy?utm_source=footer",
        ]
    );
}

#[test]
fn output_past_the_budget_is_refused() {
    let options = |max_output_bytes| ParseOptions {
        max_output_bytes: Some(max_output_bytes),
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(GALLERY.as_bytes(), options(200)).unwrap_err(),
        ParseError::OutputTooLarge {
            max_output_bytes: 200
        }
    );
    assert!(parse(GALLERY.as_bytes(), options(1 << 20)).is_ok());
    let mut attributes = options(512);
    attributes.attributes = (0..3)
        .map(|_| AttributeQuery {
            selector: "p".into(),
            attribute: "data-x".into(),
        })
        .collect();
    let page = format!("<html><p data-x='{}'>ok</p>", "x".repeat(200));
    assert_eq!(
        parse(page.as_bytes(), attributes).unwrap_err(),
        ParseError::OutputTooLarge {
            max_output_bytes: 512
        }
    );
    assert_eq!(
        parse(b"Some plain text that runs long", options(10)).unwrap_err(),
        ParseError::OutputTooLarge {
            max_output_bytes: 10
        }
    );
}
