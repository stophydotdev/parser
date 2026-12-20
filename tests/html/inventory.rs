use stophy_parser::{CanonicalSource, OutputFormat, ParseOptions, Robots, parse};

fn options() -> ParseOptions {
    ParseOptions {
        formats: vec![OutputFormat::PageReferences],
        base_url: Some("https://example.org/docs/".into()),
        ..Default::default()
    }
}

#[test]
fn anchor_text_preserves_word_boundaries() {
    for (inside, expected) in [
        ("<h3>Title</h3><p>Subtitle</p>After", "Title Subtitle After"),
        ("Icon<img alt=Home>Page", "Icon Home Page"),
        (
            "One<br>Two<span hidden>Hidden</span><noscript>Gone</noscript>",
            "One Two",
        ),
        ("Outer<a href='inner'>Inner</a>", "Outer"),
        ("Ex<b>am</b>ple", "Example"),
    ] {
        let html = format!("<html><a href='post'>{inside}</a></html>");
        let refs = parse(html.as_bytes(), options())
            .unwrap()
            .page_references
            .unwrap();
        assert_eq!(refs.links[0].text, expected, "{inside}");
    }
}

#[test]
fn relative_canonical_and_empty_fallback() {
    for (href, source, path) in [
        ("../post", CanonicalSource::Link, "post"),
        (" ", CanonicalSource::OpenGraph, "docs/social"),
    ] {
        let html = format!(
            "<html><link rel=canonical href='{href}'><meta property='og:url' content='social'><meta name=robots content='index, follow'></html>"
        );
        let m = parse(html.as_bytes(), options()).unwrap().metadata;
        assert_eq!(m.canonical_source, Some(source));
        assert_eq!(
            m.canonical_url.unwrap(),
            format!("https://example.org/{path}")
        );
        assert_eq!(m.robots, Some(Robots::default()));
    }
}

#[test]
fn non_html_has_no_page_inventory() {
    assert!(
        parse(b"a,b\n1,2\n3,4\n", options())
            .unwrap()
            .page_references
            .is_none()
    );
}

#[cfg(feature = "serialization")]
#[test]
fn serialized_html_fields() {
    let doc = parse(br#"<html><meta property="og:url" content="/page"><meta name="robots" content="nofollow"><a href="/a" rel="ugc">Read</a></html>"#,options()).unwrap();
    let json = serde_json::to_value(doc).unwrap();
    assert_eq!(json["metadata"]["canonicalSource"], "openGraph");
    assert_eq!(
        json["metadata"]["robots"],
        serde_json::json!({"noindex":false,"nofollow":true})
    );
    assert_eq!(
        json["pageReferences"],
        serde_json::json!({"links":[{"url":"https://example.org/a","text":"Read","rel":"ugc"}],"images":[]})
    );
}
