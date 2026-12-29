use stophy_parser::{ParseOptions, Render, parse};

use super::{ARTICLE, markdown};

#[test]
fn keeps_article_examples_and_drops_sidebars() {
    for (example, expected) in [
        (
            "<table><tr><th>Show</th></tr><tr><td>Waltz</td></tr></table>",
            "Waltz",
        ),
        ("<pre><code>let n = 1;</code></pre>", "let n = 1;"),
        ("<figure><img src='map.png' alt='Plan'></figure>", "map.png"),
    ] {
        let html = format!(
            "<body><main><article><p>{}</p><aside>{example}</aside>
        <aside class=related><figure><a href='/more'>More stories</a></figure></aside>
        <aside class=ad><figure><img src='advert.png'></figure></aside>
        <aside><nav><code>Menu</code></nav></aside>
        <aside><a href='/other'>Other news</a></aside></article></main></body>",
            "The next example shows how to write accessible markup. ".repeat(14)
        );
        let text = super::markdown(&html, ParseOptions::default());
        assert!(text.contains(expected), "{text}");
        for dropped in ["More stories", "advert.png", "Menu", "Other news"] {
            assert!(!text.contains(dropped), "{text}");
        }
    }
}

#[test]
fn a_heading_survives_two_edit_links() {
    let html = format!(
        "<body><article><div><h2>Géographie</h2><span>[<a href='e'>modifier</a> | <a href='s'>modifier le code</a>]</span></div><p>{}</p></article></body>",
        "Paris se trouve en France. ".repeat(30)
    );
    let text = super::markdown(&html, ParseOptions::default());
    assert!(text.starts_with("## Géographie\n"), "{text}");
    assert!(!text.contains("modifier"));
}

#[test]
fn short_shells_need_rendering_but_short_articles_do_not() {
    for (body, expected) in [
        (
            "<div id=root>Starting up…</div><script>start()</script>",
            Render::Needed,
        ),
        (
            "<script src='/app.bundle.js'></script>Starting…",
            Render::Needed,
        ),
        (
            "<script type=module src='/assets/index.js'></script>Wait…",
            Render::Needed,
        ),
        (
            "<noscript>Enable JavaScript</noscript>One moment<script>start()</script>",
            Render::Needed,
        ),
        (
            "<p>Open today.</p><script>analytics()</script>",
            Render::NotNeeded,
        ),
        (
            "<div id=app>Opening times are Monday to Friday, from nine to five.</div>",
            Render::NotNeeded,
        ),
    ] {
        let html = format!("<body>{body}</body>");
        let doc = parse(html.as_bytes(), ParseOptions::default()).unwrap();
        assert_eq!(doc.pages[0].render, expected, "{body}");
    }
}

#[test]
fn one_parse_keeps_whole_page_references_separate_from_selected_text() {
    use stophy_parser::{Images, OutputFormat, page_images, page_links};
    let html = br#"<html><base href="https://example.org/docs/">
        <nav><a href="intro#top" rel="nofollow ugc">Go <b>to</b> Intro</a><img src="logo.png"></nav>
        <main>Selected<a href="intro#more">Again</a></main>
        <a href="/empty"></a><area href="map" rel="external">
        <a href="photo"><img alt="View" srcset="low 1x, high 2x"></a></html>"#;
    let doc = parse(
        html,
        ParseOptions {
            formats: vec![OutputFormat::PageReferences],
            include_tags: vec!["main".into()],
            images: Images::Omit,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!doc.pages[0].markdown.contains("Intro"));
    assert_eq!(doc.links.len(), 1);
    assert!(doc.images.is_empty());
    let refs = doc.page_references.unwrap();
    assert_eq!(
        refs.links.iter().map(|link| &link.url).collect::<Vec<_>>(),
        page_links(html, None).unwrap().iter().collect::<Vec<_>>()
    );
    assert_eq!(refs.images, page_images(html, None).unwrap());
    assert_eq!(
        refs.links
            .iter()
            .map(|l| (l.text.as_str(), l.rel.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Go to Intro", "nofollow ugc"),
            ("", ""),
            ("", "external"),
            ("View", "")
        ]
    );
}

#[test]
fn canonical_origin_and_combined_robots_rules() {
    use stophy_parser::{CanonicalSource, Robots};
    let both = Some(Robots {
        noindex: true,
        nofollow: true,
    });
    for (tags, url, source, robots) in [
        (
            "<meta property='og:url' content='fallback'><link rel='Canonical' href='preferred'><meta name='robots' content='NOINDEX, follow'><meta name='Robots' content='nofollow'>",
            Some("preferred"),
            Some(CanonicalSource::Link),
            both,
        ),
        (
            "<meta property='og:url' content='fallback'><meta name=robots content=none>",
            Some("fallback"),
            Some(CanonicalSource::OpenGraph),
            both,
        ),
        ("<meta name=googlebot content=noindex>", None, None, None),
        (
            "<meta name=robots content='noindex,follow'>",
            None,
            None,
            Some(Robots {
                noindex: true,
                nofollow: false,
            }),
        ),
    ] {
        let html = format!("<html>{tags}</html>");
        let m = parse(html.as_bytes(), ParseOptions::default())
            .unwrap()
            .metadata;
        assert_eq!(
            (m.canonical_url.as_deref(), m.canonical_source, m.robots),
            (url, source, robots),
            "{tags}"
        );
    }
}

#[test]
fn page_references_count_toward_the_output_limit() {
    use stophy_parser::{OutputFormat, ParseError};
    let html = "<html><nav><a href='a'></a><a href='b'></a></nav><main>Read</main></html>";
    let options = ParseOptions {
        formats: vec![OutputFormat::PageReferences],
        base_url: Some(format!("https://example.org/{}/", "a".repeat(3000))),
        max_output_bytes: Some(4096),
        ..Default::default()
    };
    assert!(matches!(
        parse(html.as_bytes(), options),
        Err(ParseError::OutputTooLarge { .. })
    ));
}

#[test]
fn keeps_author_lines_and_content_whose_class_starts_like_author() {
    for class in [
        "authorization",
        "authority-info",
        "authoringSteps",
        "authoritative",
        "authorized-users",
        "author-note",
        "authors-note",
    ] {
        let note = format!(r#"<div class="{class}">Send the token with every request.</div>"#);
        let html = ARTICLE.replacen("<p>Farmers", &format!("{note}<p>Farmers"), 1);
        let text = markdown(&html, ParseOptions::default());
        assert!(text.contains("Send the token"), "{class} was dropped");
    }
    for class in ["author", "authors", "author-name", "authorName", "byline"] {
        for name in ["Bo Lind", r#"<a href="/bo">Bo Lind</a>"#] {
            let line = format!(r#"<div class="{class}">{name}</div>"#);
            let html = ARTICLE.replacen("<p>Farmers", &format!("{line}<p>Farmers"), 1);
            let text = markdown(&html, ParseOptions::default());
            assert!(text.contains("Bo Lind"), "{class} was dropped");
        }
    }
}

#[test]
fn keeps_the_tags_of_an_article_and_the_line_under_its_title() {
    let tags: String = ["rain", "farms", "valley", "winter", "water", "soil"]
        .map(|tag| format!(r#"<li><a href="/tag/{tag}">{tag}</a></li>"#))
        .concat();
    for list in [
        format!(r#"<ul class="post-tags">{tags}</ul>"#),
        format!(r#"<div class="tags"><ul>{tags}</ul></div>"#),
    ] {
        let html = ARTICLE
            .replacen("<p>Farmers", &format!("{list}<p>Farmers"), 1)
            .replacen("By Ana Diaz", r#"By <a href="/ana">Ana Diaz</a>"#, 1);
        let text = markdown(&html, ParseOptions::default());
        assert!(text.contains("[soil](/tag/soil)"), "{text}");
        assert!(text.contains("By [Ana Diaz](/ana), March 3"), "{text}");
        for dropped in ["Sport", "Snow in the hills", "Copyright", "Share"] {
            assert!(!text.contains(dropped), "{dropped} in {text}");
        }
    }
}

#[test]
fn a_listing_keeps_its_comment_counts() {
    let stories: String = (1..7)
        .map(|at| {
            format!(
                r#"<li class="story"><a href="/s/{at}">Story number {at}</a> <span class="points">{at}0 points</span> <a class="comments" href="/c/{at}">{at}2 comments</a></li>"#
            )
        })
        .collect();
    let html = format!(
        r#"<html><body><nav><a href="/new">Newest</a></nav><ol>{stories}</ol><div class="comments"><p>A reader wrote this.</p></div><footer>Contact us</footer></body></html>"#
    );
    let text = markdown(&html, ParseOptions::default());
    assert_eq!(text.matches("2 comments](/c/").count(), 6, "{text}");
    assert_eq!(text.matches("0 points").count(), 6, "{text}");
    for dropped in ["Newest", "A reader", "Contact us"] {
        assert!(!text.contains(dropped), "{dropped} in {text}");
    }
}
