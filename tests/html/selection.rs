use super::{ParseOptions, markdown};

fn article(body: &str, sidebar: &str) -> String {
    let html = format!(
        "<body><main><article><p>{}</p>{body}</article>{sidebar}</main></body>",
        "A long article with plenty of prose, so the cleaner will run. ".repeat(15)
    );
    markdown(&html, ParseOptions::default())
}

#[test]
fn ignores_chrome_inside_and_beside_articles() {
    for contents in [
        "<div class=ad><figure><img alt=Ad src='ad.png'></figure></div>",
        "<div class=related><pre>Related</pre></div>",
        "<nav><pre>Navigate</pre></nav>",
        "<form><pre>Offer</pre></form>",
        "<figure><img src='icon.png'></figure>",
        "<figure><img src='inbox.png'></figure><h3>Subscribe</h3><form><input type=email></form>",
        "<pre>Example</pre><form><input type=email></form>",
        "<code>_ga</code>",
    ] {
        let aside =
            format!("<aside class=callout><p>Sponsored by Acme Corp.</p>{contents}</aside>");
        assert!(!article(&aside, "").contains("Sponsored"), "{contents}");
    }
    for contents in [
        "<code>_ga</code>",
        "<pre>Promo</pre>",
        "<figure>Offer</figure>",
    ] {
        let sidebar = format!("<aside class=notice>Cookies {contents}</aside>");
        assert!(!article("", &sidebar).contains("Cookies"), "{contents}");
    }
}

#[test]
fn tutorial_examples_can_sit_directly_in_main() {
    let html = format!(
        "<body><main><p>{}</p><aside class='box box-example'><pre>Sample</pre></aside></main></body>",
        "Read this guide to accessible tables. ".repeat(20)
    );
    assert!(markdown(&html, ParseOptions::default()).contains("Sample"));
}

#[test]
fn titled_sections_still_need_substance() {
    for (class, body, keep) in [
        (
            "contact",
            "<p><a href='/a'>Email</a> | <a href='/b'>Phone</a> | <a href='/c'>Chat</a> (24/7)</p>",
            false,
        ),
        (
            "shopping",
            "<p>Products available at the local store.</p>",
            false,
        ),
        (
            "plain",
            "<p><a href='/a'>A very long link</a> today</p>",
            false,
        ),
        ("plain", "<pre>Example</pre>", true),
        (
            "plain",
            "<table><tr><th>Show</th></tr><tr><td>Waltz</td></tr></table>",
            true,
        ),
    ] {
        let section = format!("<section class='{class}'><h2>Topic</h2>{body}</section>");
        assert_eq!(article(&section, "").contains("Topic"), keep, "{section}");
    }
}

#[test]
fn product_sections_keep_photos_and_size_links() {
    for (section, expected) in [
        (
            r#"<section class="media"><h2>Photos</h2><p>Front and side views.</p></section>"#,
            &["## Photos", "Front and side views."][..],
        ),
        (
            r#"<section><h2>Sizes</h2><ul><li><a href="/s">Small</a></li><li><a href="/m">Medium</a></li></ul></section>"#,
            &[
                "## Sizes",
                "[Small](https://shop.example/s)",
                "[Medium](https://shop.example/m)",
            ][..],
        ),
    ] {
        let html = format!(
            "<body><main><h1>Leather Boot</h1><p>Full-grain leather boot built for all-day comfort.</p>{section}</main></body>"
        );
        let text = markdown(
            &html,
            ParseOptions {
                base_url: Some("https://shop.example/products/boot".into()),
                ..Default::default()
            },
        );
        for part in expected {
            assert!(text.contains(part), "{part} missing from {text}");
        }
    }
}
