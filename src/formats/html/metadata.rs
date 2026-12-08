use super::parse::Document;
use super::url;
use crate::{MetaTag, Metadata};

/// Reads the page's own description of itself. Each field takes the first tag the page gives
/// from its list, in list order, so a plain `description` wins over an Open Graph one.
pub(super) fn metadata(document: &Document, base: Option<&str>) -> Metadata {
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
    Metadata {
        title: present(collapse(document.str(document.title)))
            .or_else(|| find(&["og:title", "twitter:title"])),
        description: find(&["description", "og:description", "twitter:description"]),
        language: present(collapse(document.str(document.language)))
            .or_else(|| find(&["content-language", "language", "dc.language"])),
        author: find(&["author", "article:author", "dc.creator", "parsely-author"]),
        published: find(&[
            "article:published_time",
            "datePublished",
            "og:published_time",
            "dc.date",
            "dcterms.created",
            "pubdate",
            "publish-date",
            "date",
        ]),
        modified: find(&[
            "article:modified_time",
            "dateModified",
            "og:updated_time",
            "dcterms.modified",
            "last-modified",
        ]),
        site_name: find(&["og:site_name", "application-name"]),
        canonical_url: link("canonical").or_else(|| find(&["og:url"]).map(resolve)),
        image: find(&[
            "og:image",
            "og:image:url",
            "twitter:image",
            "twitter:image:src",
        ])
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
    }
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
            </head><body><meta itemprop="dateModified" content="2024-03-04"></body></html>"#;
        let metadata = metadata(&parse(html, false), Some("https://news.example/x"));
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
        assert_eq!(metadata.tags.len(), 8);
        assert_eq!(metadata.tags[0].name, "og:description");
    }

    #[test]
    fn a_page_without_head_tags_has_no_metadata() {
        assert_eq!(
            metadata(&parse("<p>x</p>", false), None),
            Metadata::default()
        );
        let titled = metadata(
            &parse("<meta property='og:title' content='Only OG'>", false),
            None,
        );
        assert_eq!(titled.title.as_deref(), Some("Only OG"));
    }
}
