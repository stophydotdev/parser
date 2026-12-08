use stophy_parser::{ExtractError, ExtractOptions, Format, extract};

fn markdown(html: &str, options: ExtractOptions) -> String {
    let document = extract(html.as_bytes(), options).expect("page should convert");
    assert_eq!(document.total_pages, 1);
    document
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

const ARTICLE: &str = r#"<!doctype html>
<html><head><title>Rain returns</title><script>var nav = "<p>no</p>";</script></head>
<body>
<header class="site-header"><nav><ul><li><a href="/">Home</a></li><li><a href="/news">News</a></li>
<li><a href="/sport">Sport</a></li><li><a href="/weather">Weather</a></li></ul></nav></header>
<main>
<article>
<h1>Rain returns to the valley</h1>
<div class="byline">By Ana Diaz, March 3</div>
<div class="article-body">
<p>After a dry winter, steady rain fell across the valley on Tuesday, filling reservoirs that had dropped to record lows.</p>
<p>Farmers welcomed the change, although forecasters warned that the soil, baked hard for months, would shed much of the water.</p>
<div class="share-tools"><a href="https://facebook.com/share">Share</a> <a href="https://x.com/share">Post</a></div>
<p>The district expects to lift <a href="/rules">watering limits</a> next month if the rain continues, officials said on Wednesday.</p>
<figure><img src="/img/rain.jpg" alt="Rain over the hills"><figcaption>Photo: Staff</figcaption></figure>
<p>Officials will review the forecast again in two weeks, before the planting season starts, and publish their decision online.</p>
</div>
<aside class="related"><h2>Related</h2><ul><li><a href="/a">Snow in the hills</a></li>
<li><a href="/b">Dry winter ends</a></li><li><a href="/c">Reservoir levels</a></li></ul></aside>
</article>
</main>
<section id="comments"><h3>Comments</h3><p>First! This is the best article I have read about the weather all week long.</p></section>
<footer class="site-footer"><p>Copyright 2024 Valley News. All rights reserved. Contact us for licensing.</p></footer>
</body></html>"#;

#[test]
fn keeps_the_article_and_drops_page_furniture() {
    let options = ExtractOptions {
        base_url: Some("https://news.example/2024/03/rain".into()),
        ..ExtractOptions::default()
    };
    assert_eq!(
        markdown(ARTICLE, options),
        "After a dry winter, steady rain fell across the valley on Tuesday, filling reservoirs \
         that had dropped to record lows.\n\n\
         Farmers welcomed the change, although forecasters warned that the soil, baked hard for \
         months, would shed much of the water.\n\n\
         The district expects to lift [watering limits](https://news.example/rules) next month \
         if the rain continues, officials said on Wednesday.\n\n\
         ![Rain over the hills](https://news.example/img/rain.jpg)\n\n\
         Officials will review the forecast again in two weeks, before the planting season \
         starts, and publish their decision online."
    );
}

#[test]
fn whole_page_keeps_navigation_and_footer() {
    let options = ExtractOptions {
        whole_page: true,
        ..ExtractOptions::default()
    };
    let page = markdown(ARTICLE, options);
    assert!(page.starts_with("- [Home](/)\n- [News](/news)"), "{page}");
    assert!(page.ends_with("Contact us for licensing."), "{page}");
    assert!(!page.contains("no</p>"));
}

#[test]
fn renders_markdown_structure() {
    let html = r#"<html><body><div class="post-content">
<h2>Setup &amp; <em>use</em></h2>
<p>Install the <code>parser</code> crate, then call it with <strong>raw bytes</strong> or text.
Pages can be large, so the conversion streams through them once.</p>
<ol><li>Fetch the page</li><li>Convert it<ul><li>with a base URL</li></ul></li></ol>
<pre><code class="language-rust">let page = extract(&amp;bytes, options)?;
println!("{}", page.pages[0].markdown);</code></pre>
<blockquote><p>Fast and simple, which is what we needed for every scrape.</p></blockquote>
<table><thead><tr><th>Format</th><th>Pages</th></tr></thead>
<tbody><tr><td>HTML</td><td>1</td></tr><tr><td>PDF | XPS</td><td>many</td></tr></tbody></table>
<p>Read the <a href="docs/guide.html">guide</a> or <a href="javascript:void(0)">nothing</a>.</p>
</div></body></html>"#;
    let options = ExtractOptions {
        base_url: Some("https://example.com/blog/post".into()),
        ..ExtractOptions::default()
    };
    assert_eq!(
        markdown(html, options),
        "## Setup & *use*\n\n\
         Install the `parser` crate, then call it with **raw bytes** or text. Pages can be \
         large, so the conversion streams through them once.\n\n\
         1. Fetch the page\n\
         2. Convert it\n   \
         - with a base URL\n\n\
         ```rust\n\
         let page = extract(&bytes, options)?;\n\
         println!(\"{}\", page.pages[0].markdown);\n\
         ```\n\n\
         > Fast and simple, which is what we needed for every scrape.\n\n\
         | Format | Pages |\n\
         | --- | --- |\n\
         | HTML | 1 |\n\
         | PDF \\| XPS | many |\n\n\
         Read the [guide](https://example.com/blog/docs/guide.html) or nothing."
    );
}

#[test]
fn decodes_raw_http_responses() {
    use std::io::Write;
    let latin1 = b"<html><head><meta charset=\"windows-1252\"></head><body>\
        <p>Caf\xe9 cr\xe8me, na\xefve fa\xe7ade: the menu changes every single day.</p>\
        </body></html>";
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(latin1).unwrap();
    let body = gzip.finish().unwrap();
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(&body);

    assert_eq!(Format::detect(&response), Some(Format::Html));
    let document = extract(&response, ExtractOptions::default()).unwrap();
    assert_eq!(
        document.pages[0].markdown,
        "Caf\u{e9} cr\u{e8}me, na\u{ef}ve fa\u{e7}ade: the menu changes every single day."
    );
}

#[test]
fn a_web_page_is_one_page() {
    let html = "<!DOCTYPE html><p>Hello there, this is a short page.</p>";
    let document = extract(html.as_bytes(), ExtractOptions::default()).unwrap();
    assert_eq!(document.pages.len(), 1);
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(
        extract(
            html.as_bytes(),
            ExtractOptions {
                pages: Some(1..=2),
                ..ExtractOptions::default()
            }
        ),
        Err(ExtractError::PageOutOfRange {
            page: 2,
            total_pages: 1
        })
    );
    assert_eq!(Format::detect(b"%PDF-1.7 <html>"), Some(Format::Pdf));
    assert_eq!(Format::detect(b"  <HTML lang=en>"), Some(Format::Html));
    assert_eq!(Format::detect(b"plain text"), Some(Format::Text));
    assert_eq!(
        Format::detect(b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\n\r\n<p>Hi</p>"),
        Some(Format::Html)
    );
}

#[test]
fn the_headline_that_repeats_the_title_is_metadata() {
    let html = "<html><head><title>Big news | Daily</title></head><body><article>\
        <h1>Big news</h1><p>Something happened today, and people across the town are talking \
        about it in the market, at the station and on the long walk home.</p>\
        <h2>What comes next</h2><p>Nobody knows yet, but the council meets again on Friday to \
        decide whether the plan goes ahead or waits for another year.</p></article></body></html>";
    let page = markdown(html, ExtractOptions::default());
    assert!(page.starts_with("Something happened today"), "{page}");
    assert!(page.contains("\n\n## What comes next\n\n"), "{page}");
}

#[test]
fn survives_truncated_and_malformed_markup() {
    for end in (0..ARTICLE.len()).filter(|&end| ARTICLE.is_char_boundary(end)) {
        let options = ExtractOptions {
            whole_page: end % 2 == 0,
            ..ExtractOptions::default()
        };
        extract(format!("<html>{}", &ARTICLE[..end]).as_bytes(), options).unwrap();
    }
    for html in [
        "<html><!-- unclosed",
        "<html><script>never closed",
        "<html><svg><svg></svg>",
        "<html><p a=\"unterminated>",
        "<html>&#x110000;&#0;&#xd800;&amp &unknownentity; &#",
        "<html></></x y=1 =2><a href='javascript:alert(1)'>x</a><img src=data:,>",
        "<html><table><td>a<tr><th>b</table></td></tr>",
    ] {
        extract(html.as_bytes(), ExtractOptions::default()).unwrap();
    }
    let deep = format!("<html>{}text", "<div><span>".repeat(50_000));
    let page = markdown(&deep, ExtractOptions::default());
    assert_eq!(page, "text");
}

#[test]
fn reports_metadata_links_and_images_of_the_converted_content() {
    let page = ARTICLE.replace(
        "<title>Rain returns</title>",
        "<title>Rain returns</title><meta name=\"description\" content=\"Rain ends a dry winter.\">\
         <link rel=\"canonical\" href=\"/2024/03/rain\">",
    );
    let options = ExtractOptions {
        base_url: Some("https://news.example/2024/03/rain".into()),
        ..ExtractOptions::default()
    };
    let document = extract(page.as_bytes(), options).unwrap();
    assert_eq!(document.metadata.title.as_deref(), Some("Rain returns"));
    assert_eq!(
        document.metadata.description.as_deref(),
        Some("Rain ends a dry winter.")
    );
    assert_eq!(
        document.metadata.canonical_url.as_deref(),
        Some("https://news.example/2024/03/rain")
    );
    let links: Vec<_> = document
        .links
        .iter()
        .map(|link| link.url.as_str())
        .collect();
    assert_eq!(links, ["https://news.example/rules"]);
    assert_eq!(document.links[0].text, "watering limits");
    assert_eq!(document.images.len(), 1);
    assert_eq!(document.images[0].url, "https://news.example/img/rain.jpg");
    assert_eq!(document.images[0].alt, "Rain over the hills");
    assert_eq!(document.pages[0].html, None);
}

#[test]
fn include_and_exclude_selectors_choose_what_converts() {
    let options = ExtractOptions {
        include: vec!["aside.related, #comments".into()],
        exclude: vec!["h2, h3".into()],
        ..ExtractOptions::default()
    };
    let document = extract(ARTICLE.as_bytes(), options).unwrap();
    assert_eq!(
        document.pages[0].markdown,
        "- [Snow in the hills](/a)\n- [Dry winter ends](/b)\n- [Reservoir levels](/c)\n\n\
         First! This is the best article I have read about the weather all week long."
    );
    assert_eq!(document.links.len(), 3);

    let options = ExtractOptions {
        exclude: vec![".article-body > figure".into()],
        ..ExtractOptions::default()
    };
    let document = extract(ARTICLE.as_bytes(), options).unwrap();
    assert!(!document.pages[0].markdown.contains("rain.jpg"));
    assert!(document.images.is_empty());

    let options = ExtractOptions {
        include: vec!["div:first-child".into()],
        ..ExtractOptions::default()
    };
    assert_eq!(
        extract(ARTICLE.as_bytes(), options),
        Err(ExtractError::InvalidSelector {
            selector: "div:first-child".into()
        })
    );
}

#[test]
fn cleaned_html_holds_the_same_content_as_the_markdown() {
    let options = ExtractOptions {
        include: vec!["figure".into()],
        cleaned_html: true,
        base_url: Some("https://news.example/".into()),
        ..ExtractOptions::default()
    };
    let document = extract(ARTICLE.as_bytes(), options).unwrap();
    assert_eq!(
        document.pages[0].html.as_deref(),
        Some(
            "<figure><img src=\"https://news.example/img/rain.jpg\" alt=\"Rain over the hills\">\
             <figcaption>Photo: Staff</figcaption></figure>"
        )
    );
}

#[test]
fn other_formats_leave_the_web_fields_empty() {
    let document = extract(
        b"a,b\n1,2\n",
        ExtractOptions {
            format: Some(Format::Csv),
            ..ExtractOptions::default()
        },
    )
    .unwrap();
    assert_eq!(document.metadata, stophy_parser::Metadata::default());
    assert!(document.links.is_empty() && document.images.is_empty());
}
