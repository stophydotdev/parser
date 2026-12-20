use stophy_parser::{Images, ParseOptions, Render, parse};

fn render(body: &str, options: ParseOptions) -> Render {
    let html = format!("<body>{body}</body>");
    parse(html.as_bytes(), options).unwrap().pages[0].render
}

#[test]
fn scripts_and_app_markers_work_together() {
    for marker in [
        "<app-root></app-root>",
        "<main id=app></main>",
        "<div id=' Root '></div>",
        "<div id=app-root></div>",
        "<div id=react-root></div>",
        "<div id=___gatsby></div>",
        "<div id=svelte></div>",
        "<div id=__next></div>",
        "<div id=__nuxt></div>",
        "<noscript>Enable scripts</noscript>",
    ] {
        let body = format!("{marker}Opening…");
        assert_eq!(
            render(&body, Default::default()),
            Render::NotNeeded,
            "{body}"
        );
        assert_eq!(
            render(&format!("{body}<script>run()</script>"), Default::default()),
            Render::Needed,
            "{body}"
        );
    }
    for body in [
        "<script type=' module ' src='/app.js'></script>Wait…",
        "<script src='/main.a1b2c3.js?v=1'></script>Wait…",
        "<script src='bundle.8a9b0c.js'></script>Wait…",
        "<script>run()</script>Please enable JavaScript to run this app.",
        "<script>run()</script>JavaScript is required to use this site.",
    ] {
        assert_eq!(render(body, Default::default()), Render::Needed, "{body}");
    }
    for (size, expected) in [(16383, Render::NotNeeded), (16384, Render::Needed)] {
        assert_eq!(
            render(
                &format!("<script>{}</script>Wait…", "x".repeat(size)),
                Default::default()
            ),
            expected
        );
    }
}

#[test]
fn counts_visible_characters_before_filtering() {
    for (count, expected) in [(32, Render::Needed), (33, Render::NotNeeded)] {
        let body = format!(
            "<script>run()</script><div id=root><a href='https://example.org/a-long-address-here'>{}</a></div>",
            "é".repeat(count)
        );
        assert_eq!(render(&body, Default::default()), expected);
    }
    for content in [
        "<header>These are the current opening hours for this week.</header>",
        "<img src='comic.png' alt='Comic'>",
    ] {
        let body = format!("<script>run()</script><div id=root>Today</div>{content}");
        assert_eq!(
            render(
                &body,
                ParseOptions {
                    images: Images::Omit,
                    ..Default::default()
                }
            ),
            Render::NotNeeded
        );
    }
}

#[test]
fn deliberate_filters_and_recovered_articles_suppress_short_shell_hints() {
    let body = "<script>run()</script><div id=root>Today</div>";
    for (include_tags, exclude_tags) in [(vec!["div".into()], vec![]), (vec![], vec!["div".into()])]
    {
        assert_eq!(
            render(
                body,
                ParseOptions {
                    include_tags,
                    exclude_tags,
                    ..Default::default()
                }
            ),
            Render::NotNeeded
        );
    }
    let recovered = r#"<script>run()</script><div id=root></div><script type="application/ld+json">{"@type":"Article","articleBody":"Recovered"}</script>"#;
    assert_eq!(render(recovered, Default::default()), Render::NotNeeded);
}
