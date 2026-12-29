use serde_json::Value;

use super::parse::Document;
use super::url;
use crate::{Alternate, CanonicalSource, MetaTag, Metadata, Robots};

/// Reads the page's own description of itself from its tags and its JSON-LD `items`. Each
/// field takes the first tag the page gives from its list, in list order, so a plain
/// `description` wins over an Open Graph one.
pub(super) fn metadata(document: &Document, base: Option<&str>, items: &[Value]) -> Metadata {
    let tags: Vec<MetaTag> = document
        .meta
        .iter()
        .filter_map(|&(name, content)| {
            let name = document.str(name).trim();
            let content = collapse(document.str(content));
            (!name.is_empty() && !content.is_empty()).then(|| MetaTag {
                name: name.to_owned(),
                content,
            })
        })
        .collect();
    let find = |names: &[&str]| {
        names.iter().find_map(|wanted| {
            tags.iter()
                .find(|tag| tag.name.eq_ignore_ascii_case(wanted))
                .map(|tag| tag.content.clone())
        })
    };
    let link = |relation: &str| {
        document.head_links.iter().find_map(|&(rel, href)| {
            let href = document.str(href).trim();
            (!href.is_empty()
                && document
                    .str(rel)
                    .split_ascii_whitespace()
                    .any(|token| token.eq_ignore_ascii_case(relation)))
            .then(|| url::resolve(base, href))
        })
    };
    let resolve = |address: String| url::resolve(base, &address);
    let item = items.iter().find(|item| is_a(item, &PAGE_TYPES));
    let item = |key: &str| item.and_then(|item| text(&item[key]));
    let canonical = link("canonical")
        .map(|url| (url, CanonicalSource::Link))
        .or_else(|| find(&["og:url"]).map(|url| (resolve(url), CanonicalSource::OpenGraph)));
    let (canonical_url, canonical_source) = canonical.unzip();
    Metadata {
        title: present(collapse(document.str(document.title)))
            .or_else(|| find(&["og:title", "twitter:title"]))
            .or_else(|| item("headline")),
        description: find(&["description", "og:description", "twitter:description"])
            .or_else(|| item("description")),
        language: present(collapse(document.str(document.language)))
            .or_else(|| find(&["content-language", "language", "dc.language"])),
        author: find(&["author", "article:author", "dc.creator", "parsely-author"])
            .or_else(|| item("author")),
        published: find(&[
            "article:published_time",
            "datePublished",
            "og:published_time",
            "dc.date",
            "dcterms.created",
            "pubdate",
            "publish-date",
            "date",
        ])
        .or_else(|| item("datePublished")),
        modified: find(&[
            "article:modified_time",
            "dateModified",
            "og:updated_time",
            "dcterms.modified",
            "last-modified",
        ])
        .or_else(|| item("dateModified")),
        site_name: find(&["og:site_name", "application-name"]).or_else(|| item("publisher")),
        canonical_url,
        canonical_source,
        robots: robots(&tags),
        image: find(&[
            "og:image",
            "og:image:url",
            "twitter:image",
            "twitter:image:src",
        ])
        .or_else(|| item("image"))
        .map(resolve),
        favicon: link("icon"),
        keywords: find(&["keywords", "news_keywords"])
            .map(|list| {
                list.split(',')
                    .map(str::trim)
                    .filter(|keyword| !keyword.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        tags,
        feeds: document
            .feeds
            .iter()
            .map(|&href| document.str(href).trim())
            .filter(|href| !href.is_empty())
            .map(|href| url::resolve(base, href))
            .collect(),
        alternates: document
            .alternates
            .iter()
            .filter_map(|&(hreflang, href)| {
                let hreflang = document.str(hreflang).trim();
                let href = document.str(href).trim();
                (!hreflang.is_empty() && !href.is_empty()).then(|| Alternate {
                    href: url::resolve(base, href),
                    hreflang: hreflang.to_owned(),
                })
            })
            .collect(),
    }
}

/// What every `robots` tag says together, or `None` without one.
fn robots(tags: &[MetaTag]) -> Option<Robots> {
    let mut robots = None;
    for tag in tags
        .iter()
        .filter(|tag| tag.name.eq_ignore_ascii_case("robots"))
    {
        let rules = robots.get_or_insert_with(Robots::default);
        for directive in tag
            .content
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
        {
            let none = directive.eq_ignore_ascii_case("none");
            rules.noindex |= none || directive.eq_ignore_ascii_case("noindex");
            rules.nofollow |= none || directive.eq_ignore_ascii_case("nofollow");
        }
    }
    robots
}

/// Types whose properties describe the page itself, rather than a thing it mentions.
const PAGE_TYPES: [&str; 8] = [
    "Article",
    "NewsArticle",
    "BlogPosting",
    "Report",
    "ScholarlyArticle",
    "TechArticle",
    "WebPage",
    "Recipe",
];

/// The page's JSON-LD items, at the top level or in an `@graph`, in document order.
pub(super) fn linked_items(document: &Document) -> Vec<Value> {
    document
        .json_ld
        .iter()
        .filter_map(|&span| serde_json::from_str::<Value>(document.str(span)).ok())
        .flat_map(|value| match value {
            Value::Array(items) => items,
            Value::Object(ref object) if object.contains_key("@graph") => {
                object["@graph"].as_array().cloned().unwrap_or_default()
            }
            value => vec![value],
        })
        .collect()
}

/// Whether a JSON-LD item's `@type` is one of `types`.
pub(super) fn is_a(item: &Value, types: &[&str]) -> bool {
    match &item["@type"] {
        Value::String(kind) => types.contains(&kind.as_str()),
        Value::Array(kinds) => kinds
            .iter()
            .any(|kind| kind.as_str().is_some_and(|kind| types.contains(&kind))),
        _ => false,
    }
}

/// A property as text: a string, the `name` or `url` of an object, or the values of a list.
fn text(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => collapse(text),
        Value::Object(object) => text(object.get("name").or(object.get("url"))?)?,
        Value::Array(items) => items.iter().filter_map(text).collect::<Vec<_>>().join(", "),
        _ => return None,
    };
    present(text)
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn present(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn reads_head_tags_in_priority_order() {
        let html = r#"<html lang="pt-BR"><head><title> Rain
            returns </title>
            <meta property="og:description" content="OG text">
            <meta name="description" content="Plain &amp; short">
            <meta property="og:site_name" content="Valley News">
            <meta name="author" content="Ana Diaz">
            <meta property="article:published_time" content="2024-03-03T10:00:00Z">
            <meta property="og:image" content="/img/rain.jpg">
            <meta name="keywords" content="rain, valley, ,weather">
            <meta charset="utf-8">
            <link rel="canonical" href="/2024/03/rain">
            <link rel="shortcut icon" href="/favicon.ico">
            <link rel="alternate" hreflang="fr" href="/fr/2024/03/rain">
            <link rel="alternate" type="application/rss+xml" href="/feed.xml">
            <link rel="alternate" hreflang="x-default" href="https://news.example/2024/03/rain">
            </head><body><meta itemprop="dateModified" content="2024-03-04"></body></html>"#;
        let metadata = metadata_at(html, Some("https://news.example/x"));
        assert_eq!(metadata.title.as_deref(), Some("Rain returns"));
        assert_eq!(metadata.description.as_deref(), Some("Plain & short"));
        assert_eq!(metadata.language.as_deref(), Some("pt-BR"));
        assert_eq!(metadata.author.as_deref(), Some("Ana Diaz"));
        assert_eq!(metadata.published.as_deref(), Some("2024-03-03T10:00:00Z"));
        assert_eq!(metadata.modified.as_deref(), Some("2024-03-04"));
        assert_eq!(metadata.site_name.as_deref(), Some("Valley News"));
        assert_eq!(
            metadata.canonical_url.as_deref(),
            Some("https://news.example/2024/03/rain")
        );
        assert_eq!(
            metadata.image.as_deref(),
            Some("https://news.example/img/rain.jpg")
        );
        assert_eq!(
            metadata.favicon.as_deref(),
            Some("https://news.example/favicon.ico")
        );
        assert_eq!(metadata.keywords, ["rain", "valley", "weather"]);
        let alternates: Vec<(&str, &str)> = metadata
            .alternates
            .iter()
            .map(|alternate| (alternate.hreflang.as_str(), alternate.href.as_str()))
            .collect();
        assert_eq!(
            alternates,
            [
                ("fr", "https://news.example/fr/2024/03/rain"),
                ("x-default", "https://news.example/2024/03/rain")
            ]
        );
        assert_eq!(metadata.feeds, ["https://news.example/feed.xml"]);
        assert_eq!(metadata.tags.len(), 8);
        assert_eq!(metadata.tags[0].name, "og:description");
    }

    #[test]
    fn json_ld_fills_what_the_tags_leave_out() {
        let html = r#"<title>Kept</title><meta name="author" content="Tag Author">
            <script type="application/ld+json">{"@context": "https://schema.org", "@graph": [
              {"@type": "Organization", "name": "Not the page"},
              {"@type": ["NewsArticle"], "headline": "Ignored", "author": [{"@type": "Person", "name": "Ana"}, {"name": "Bo"}],
               "datePublished": "2024-03-03", "publisher": {"name": "Valley News"}, "image": {"url": "/i.jpg"}}]}</script>
            <script type="application/ld+json">{broken</script>"#;
        let metadata = metadata_at(html, Some("https://news.example/"));
        assert_eq!(metadata.title.as_deref(), Some("Kept"));
        assert_eq!(metadata.author.as_deref(), Some("Tag Author"));
        assert_eq!(metadata.published.as_deref(), Some("2024-03-03"));
        assert_eq!(metadata.site_name.as_deref(), Some("Valley News"));
        assert_eq!(
            metadata.image.as_deref(),
            Some("https://news.example/i.jpg")
        );
        let bare = metadata_of(
            "<script type=application/ld+json>{\"@type\": \"Article\", \"author\": \"Cy\"}</script>",
        );
        assert_eq!(bare.author.as_deref(), Some("Cy"));
    }

    fn metadata_of(html: &str) -> Metadata {
        metadata_at(html, None)
    }

    fn metadata_at(html: &str, base: Option<&str>) -> Metadata {
        let document = parse(html, false).unwrap();
        metadata(&document, base, &linked_items(&document))
    }

    #[test]
    fn a_page_without_head_tags_has_no_metadata() {
        assert_eq!(metadata_of("<p>x</p>"), Metadata::default());
        let titled = metadata_of("<meta property='og:title' content='Only OG'>");
        assert_eq!(titled.title.as_deref(), Some("Only OG"));
    }
}
