use stophy_parser::{Entry, Format, ParseError, ParseOptions, parse};

fn markdown(xml: &str) -> String {
    let document = parse(xml.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.total_pages, 1);
    assert_eq!(document.pages.len(), 1);
    assert_eq!(document.pages[0].number, 1);
    document.pages[0].markdown.clone()
}

#[test]
fn converts_rss_2() {
    let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:media="http://search.yahoo.com/mrss/">
  <channel>
    <title>Agency News</title>
    <link>https://example.gov/news</link>
    <description>Latest releases</description>
    <image><title>Logo</title><link>https://example.gov/logo</link><url>https://example.gov/logo.png</url></image>
    <item>
      <title>Rule &amp; order</title>
      <link>https://example.gov/news/1</link>
      <pubDate>Tue, 02 Jan 2024 10:00:00 GMT</pubDate>
      <dc:creator>Jane Doe</dc:creator>
      <description>&lt;p&gt;First &lt;b&gt;bold&lt;/b&gt; and a &lt;a href="https://example.gov/x?a=1&amp;amp;b=2"&gt;link&lt;/a&gt;.&lt;/p&gt;&lt;ul&gt;&lt;li&gt;one&lt;/li&gt;&lt;li&gt;two&lt;/li&gt;&lt;/ul&gt;</description>
      <media:content url="https://example.gov/a.jpg"/>
    </item>
    <item>
      <title>Second</title>
      <link>https://example.gov/news/2</link>
      <author>press@example.gov (Press Office)</author>
      <description>Short &amp;amp; sweet</description>
      <content:encoded><![CDATA[<h2>Details</h2><p>Full <em>text</em><br>on two lines</p><script>alert(1)</script>]]></content:encoded>
    </item>
  </channel>
</rss>"#;
    assert_eq!(
        markdown(rss),
        "\
# [Agency News](https://example.gov/news)

Latest releases

## [Rule & order](https://example.gov/news/1)

Tue, 02 Jan 2024 10:00:00 GMT · Jane Doe

First **bold** and a [link](https://example.gov/x?a=1&b=2).

- one
- two

## [Second](https://example.gov/news/2)

press@example.gov (Press Office)

#### Details

Full *text*
on two lines"
    );
}

#[test]
fn converts_rss_1_rdf() {
    let rdf = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel rdf:about="https://example.org/">
    <title>Old Feed</title>
    <link>https://example.org/</link>
    <description>RSS one</description>
    <items><rdf:Seq><rdf:li rdf:resource="https://example.org/1"/></rdf:Seq></items>
  </channel>
  <item rdf:about="https://example.org/1">
    <title>Only item</title>
    <link>https://example.org/1</link>
    <description>Plain body</description>
    <dc:date>2023-05-06</dc:date>
  </item>
</rdf:RDF>"#;
    assert_eq!(
        markdown(rdf),
        "\
# [Old Feed](https://example.org/)

RSS one

## [Only item](https://example.org/1)

2023-05-06

Plain body"
    );
}

#[test]
fn converts_atom() {
    let atom = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Atom Feed</title>
  <subtitle>Things</subtitle>
  <link rel="self" href="https://example.com/feed.atom"/>
  <link href="https://example.com/"/>
  <updated>2024-03-01T00:00:00Z</updated>
  <author><name>Feed Owner</name></author>
  <entry>
    <title type="html">Hello &lt;i&gt;there&lt;/i&gt;</title>
    <link rel="alternate" href="https://example.com/1"/>
    <link rel="enclosure" href="https://example.com/1.mp3"/>
    <updated>2024-03-02T12:00:00Z</updated>
    <published>2024-03-01T08:30:00Z</published>
    <author><name>Ada</name><email>ada@example.com</email></author>
    <summary>Just a summary</summary>
    <content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml"><p>Rich <strong>content</strong> &amp; more</p><ol><li>a</li><li>b</li></ol></div></content>
  </entry>
  <entry>
    <title>Plain &amp; simple</title>
    <link href="https://example.com/2"/>
    <updated>2024-02-01T00:00:00Z</updated>
    <content type="text">Plain text
with a break</content>
  </entry>
</feed>"#;
    assert_eq!(
        markdown(atom),
        "\
# [Atom Feed](https://example.com/)

Things

## [Hello there](https://example.com/1)

2024-03-01T08:30:00Z · Ada

Rich **content** & more

1. a
2. b

## [Plain & simple](https://example.com/2)

2024-02-01T00:00:00Z

Plain text
with a break"
    );
}

#[test]
fn drops_links_that_run_code() {
    let rss = r#"<rss version="2.0"><channel><title>T</title><item>
<title>x</title><link>javascript:alert(1)</link>
<description>&lt;a href="JaVa&amp;#x09;Script:alert(1)"&gt;bad&lt;/a&gt; &lt;a href="/relative path"&gt;rel&lt;/a&gt; &lt;img src="t.gif"&gt;&lt;img src="p.png" alt="A chart"&gt;&lt;style&gt;p{}&lt;/style&gt;</description>
</item></channel></rss>"#;
    assert_eq!(
        markdown(rss),
        "# T\n\n## x\n\nbad [rel](/relative%20path) ![](t.gif)![A chart](p.png)"
    );
}

#[test]
fn converts_sitemaps() {
    let urlset = r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:image="http://www.google.com/schemas/sitemap-image/1.1">
  <url><loc>https://example.com/</loc><lastmod>2024-01-01</lastmod><changefreq>daily</changefreq><priority>1.0</priority>
    <image:image><image:loc>https://example.com/a.png</image:loc></image:image></url>
  <url><loc>https://example.com/a|b</loc><priority>0.5</priority></url>
</urlset>"#;
    assert_eq!(
        markdown(urlset),
        "\
# Sitemap

| URL | Last modified | Change frequency | Priority |
| --- | --- | --- | --- |
| https://example.com/ | 2024-01-01 | daily | 1.0 |
| https://example.com/a\\|b |  |  | 0.5 |"
    );
    let plain = r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>https://example.com/x</loc></url></urlset>"#;
    assert_eq!(
        markdown(plain),
        "# Sitemap\n\n| URL |\n| --- |\n| https://example.com/x |"
    );
}

#[test]
fn converts_sitemap_indexes() {
    let index = r#"<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <sitemap><loc>https://example.com/s1.xml</loc><lastmod>2024-01-01</lastmod></sitemap>
  <sitemap><loc>https://example.com/s2.xml</loc></sitemap>
</sitemapindex>"#;
    assert_eq!(
        markdown(index),
        "\
# Sitemap index

| URL | Last modified |
| --- | --- |
| https://example.com/s1.xml | 2024-01-01 |
| https://example.com/s2.xml |  |"
    );
}

#[test]
fn detects_feeds_from_the_root_element() {
    let rss = br#"<?xml version="1.0"?><!-- c --><rss version="2.0"><channel/></rss>"#;
    let atom = b"\xef\xbb\xbf<feed xmlns=\"http://www.w3.org/2005/Atom\"/>";
    let sitemap = b"<urlset/>";
    let index = b"  <sitemapindex></sitemapindex>";
    let rdf = br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/"/>"#;
    for bytes in [&rss[..], atom, sitemap, index, rdf] {
        assert_eq!(Format::detect(bytes), Some(Format::Feed));
    }
    let foaf = br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/>"#;
    for bytes in [
        &foaf[..],
        b"<html><body>hi</body></html>",
        b"<!DOCTYPE html><html></html>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        b"not xml",
    ] {
        assert_ne!(Format::detect(bytes), Some(Format::Feed));
    }
}

#[test]
fn reads_latin_1_and_utf_16_feeds() {
    let latin = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><channel><title>Caf\xe9</title></channel></rss>";
    assert_eq!(markdown_bytes(latin), "# Café");
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain(
            "<rss><channel><title>Café</title></channel></rss>"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        )
        .collect();
    let hinted = ParseOptions {
        input_format: Some(Format::Feed),
        ..ParseOptions::default()
    };
    assert_eq!(parse(&utf16, hinted).unwrap().pages[0].markdown, "# Café");
}

fn markdown_bytes(bytes: &[u8]) -> String {
    parse(bytes, ParseOptions::default()).unwrap().pages[0]
        .markdown
        .clone()
}

#[test]
fn keeps_the_items_finished_before_the_document_broke() {
    let broken = "<rss><channel><title>T</title><item><title>One</title></item><item><title>Two</title></ite></channel></rss>";
    assert_eq!(markdown(broken), "# T\n\n## One");
}

#[test]
fn rejects_documents_that_are_not_feeds() {
    let hinted = ParseOptions {
        input_format: Some(Format::Feed),
        ..ParseOptions::default()
    };
    assert_eq!(
        parse(b"<html></html>", hinted.clone()),
        Err(ParseError::InvalidFeed)
    );
    assert_eq!(parse(b"", hinted), Err(ParseError::InvalidFeed));
}

#[test]
fn validates_page_ranges() {
    let rss = b"<rss><channel><title>T</title></channel></rss>";
    let pages = |range| ParseOptions {
        pages: Some(range),
        ..ParseOptions::default()
    };
    assert_eq!(parse(rss, pages(1..=1)).unwrap().pages.len(), 1);
    assert_eq!(parse(rss, pages(0..=1)), Err(ParseError::InvalidPageRange));
    assert_eq!(
        parse(rss, pages(2..=2)),
        Err(ParseError::PageOutOfRange {
            page: 2,
            total_pages: 1
        })
    );
}

#[test]
fn lists_entries_with_their_addresses_titles_and_dates() {
    let entries = |xml: &str| {
        parse(xml.as_bytes(), ParseOptions::default())
            .unwrap()
            .entries
    };
    let entry = |url: &str, title: Option<&str>, updated: Option<&str>, is_sitemap| Entry {
        url: url.to_owned(),
        title: title.map(str::to_owned),
        updated: updated.map(str::to_owned),
        is_sitemap,
    };
    let rss = r#"<rss version="2.0"><channel><title>News</title><link>https://example.gov/</link>
<item><title>Rule &amp; order</title><link> https://example.gov/1 </link><pubDate>Tue, 02 Jan 2024 10:00:00 GMT</pubDate></item>
<item><title>No link</title></item>
<item><link>https://example.gov/2</link></item>
</channel></rss>"#;
    assert_eq!(
        entries(rss),
        [
            entry(
                "https://example.gov/1",
                Some("Rule & order"),
                Some("Tue, 02 Jan 2024 10:00:00 GMT"),
                false
            ),
            entry("https://example.gov/2", None, None, false),
        ]
    );
    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>A</title>
<entry><title>One</title><link href="https://example.com/1"/><published>2024-03-01</published><updated>2024-03-02</updated></entry>
<entry><title>Two</title><link href="https://example.com/2"/><published>2024-02-01</published></entry>
</feed>"#;
    assert_eq!(
        entries(atom),
        [
            entry(
                "https://example.com/1",
                Some("One"),
                Some("2024-03-02"),
                false
            ),
            entry(
                "https://example.com/2",
                Some("Two"),
                Some("2024-02-01"),
                false
            ),
        ]
    );
    let urlset = r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
<url><loc>https://example.com/</loc><lastmod>2024-01-01</lastmod></url><url><loc>https://example.com/a</loc></url>
</urlset>"#;
    assert_eq!(
        entries(urlset),
        [
            entry("https://example.com/", None, Some("2024-01-01"), false),
            entry("https://example.com/a", None, None, false),
        ]
    );
    let index = r#"<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
<sitemap><loc>https://example.com/s1.xml</loc><lastmod>2024-01-01</lastmod></sitemap></sitemapindex>"#;
    assert_eq!(
        entries(index),
        [entry(
            "https://example.com/s1.xml",
            None,
            Some("2024-01-01"),
            true
        )]
    );
    assert!(entries("<p>Not a feed, a web page.</p>").is_empty());
}

#[test]
fn a_sitemap_past_the_protocol_limit_is_cut_and_says_so() {
    let mut urlset = String::from("<urlset>");
    for index in 0..50_001 {
        urlset.push_str(&format!(
            "<url><loc>https://example.com/{index}</loc></url>"
        ));
    }
    urlset.push_str("</urlset>");
    let document = parse(urlset.as_bytes(), ParseOptions::default()).unwrap();
    assert_eq!(document.entries.len(), 50_000);
    assert!(document.truncated);
    assert!(
        !document.pages[0]
            .markdown
            .contains("https://example.com/50000 ")
    );
    let short = "<urlset><url><loc>https://example.com/</loc></url></urlset>";
    assert!(
        !parse(short.as_bytes(), ParseOptions::default())
            .unwrap()
            .truncated
    );
}

#[test]
fn gzipped_feeds_and_sitemaps_list_their_entries() {
    use std::io::Write;
    let gzip = |xml: &str| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(xml.as_bytes()).unwrap();
        encoder.finish().unwrap()
    };
    let urls = |xml: &str| {
        parse(&gzip(xml), ParseOptions::default())
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.url)
            .collect::<Vec<_>>()
    };
    let urlset = r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
<url><loc>https://example.com/</loc></url><url><loc>https://example.com/a</loc></url></urlset>"#;
    assert_eq!(
        urls(urlset),
        ["https://example.com/", "https://example.com/a"]
    );
    let rss = r#"<rss version="2.0"><channel><title>News</title>
<item><title>One</title><link>https://example.gov/1</link></item></channel></rss>"#;
    assert_eq!(urls(rss), ["https://example.gov/1"]);
}
