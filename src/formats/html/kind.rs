use serde_json::Value;

use super::metadata::is_a;
use super::parse::Document;
use super::{forum, product, url};

const FORUM_TYPES: &[&str] = &["DiscussionForumPosting"];
const PRODUCT_TYPES: &[&str] = &["Product", "ProductGroup", "IndividualProduct"];
/// The type that encyclopedias and reference pages give themselves too.
const PLAIN_ARTICLE: &str = "Article";
/// News and blog types. A reference page's `TechArticle` is left out: its heading is content.
const ARTICLE_TYPES: &[&str] = &[
    PLAIN_ARTICLE,
    "NewsArticle",
    "AnalysisNewsArticle",
    "OpinionNewsArticle",
    "ReportageNewsArticle",
    "ReviewNewsArticle",
    "BackgroundNewsArticle",
    "BlogPosting",
    "LiveBlogPosting",
    "Report",
    "ScholarlyArticle",
];

/// What a page is, when that changes which of its parts are content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Kind {
    /// A forum thread: every post is content, and each post's furniture is not.
    pub forum: bool,
    /// A product page: the product's details are content, and its reviews and other products
    /// are not.
    pub product: bool,
    /// A page that declares itself an article, whose headline is metadata rather than text.
    pub article: bool,
}

impl Kind {
    /// Whether the page is a forum thread, a product or an article.
    pub(super) fn is_known(self) -> bool {
        self.forum || self.product || self.article
    }

    /// Reads the kind from the page's addresses, such as its URL and canonical URL, and from
    /// the types of its top-level JSON-LD `items` and microdata. A JSON-LD product counts only
    /// when it is for sale, since review articles describe the product they review too. An
    /// article declares itself by `og:type`, JSON-LD or microdata, except that a plain JSON-LD
    /// `Article` whose `og:type` is `website` is a page like any other.
    pub(super) fn of(document: &Document, items: &[Value], addresses: &[Option<&str>]) -> Self {
        let addresses: Vec<(String, String)> = addresses
            .iter()
            .flatten()
            .map(|address| url::host_and_path(address))
            .collect();
        let item_type = |wanted: &str| {
            document
                .item_types
                .iter()
                .any(|&span| document.str(span).contains(wanted))
        };
        let open_graph = |kind: &str| {
            document.meta.iter().any(|&(name, content)| {
                document.str(name).trim().eq_ignore_ascii_case("og:type")
                    && document.str(content).trim().eq_ignore_ascii_case(kind)
            })
        };
        let website = open_graph("website");
        Self {
            forum: addresses
                .iter()
                .any(|(host, path)| forum::is_forum_address(host, path))
                || items.iter().any(|item| is_a(item, FORUM_TYPES))
                || item_type("DiscussionForumPosting"),
            product: addresses
                .iter()
                .any(|(_, path)| product::is_product_path(path))
                || items.iter().any(|item| {
                    is_a(item, PRODUCT_TYPES)
                        && (item.get("offers").is_some() || item.get("hasVariant").is_some())
                })
                || item_type("schema.org/Product"),
            article: open_graph("article")
                || items.iter().any(|item| {
                    is_a(item, ARTICLE_TYPES) && !(website && is_a(item, &[PLAIN_ARTICLE]))
                })
                || document.item_types.iter().any(|&span| {
                    document
                        .str(span)
                        .rsplit('/')
                        .next()
                        .is_some_and(|kind| ARTICLE_TYPES.contains(&kind.trim()))
                }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::metadata::linked_items;
    use super::super::parse::parse;
    use super::*;

    fn kind(html: &str, address: Option<&str>, canonical: Option<&str>) -> Kind {
        let document = parse(html, false).unwrap();
        Kind::of(&document, &linked_items(&document), &[address, canonical])
    }

    #[test]
    fn reads_the_kind_from_addresses_json_ld_and_top_level_microdata() {
        let article = Kind::default();
        assert_eq!(
            kind("", Some("https://news.example/2024/rain"), None),
            article
        );
        assert!(kind("", Some("https://shop.example/products/boot?v=2"), None).product);
        assert!(
            kind(
                "",
                Some("https://x.example/a"),
                Some("https://x.example/dp/B01")
            )
            .product
        );
        assert!(kind("", Some("https://forum.example/"), None).forum);
        assert!(kind("", Some("https://news.ycombinator.com/item?id=1"), None).forum);
        assert_eq!(
            kind("", Some("https://www.weforum.org/stories/x"), None),
            article
        );
        assert_eq!(
            kind("", Some("https://wiki.example/Forum_of_Trajan"), None),
            article
        );
        assert!(kind("", Some("https://x.example/viewtopic.php?t=1"), None).forum);
        let graph = r#"<script type="application/ld+json">{"@graph": [{"@type": "WebPage"},
            {"@type": ["DiscussionForumPosting"]}]}</script>"#;
        assert!(kind(graph, None, None).forum);
        let reviewed = r#"<script type="application/ld+json">{"@type": "Review",
            "itemReviewed": {"@type": "Product"}}</script>"#;
        assert_eq!(kind(reviewed, None, None), article);
        let review = r#"<script type="application/ld+json">{"@type": "Product",
            "review": {"@type": "Review"}}</script>"#;
        assert_eq!(kind(review, None, None), article);
        let sold = r#"<script type="application/ld+json">{"@type": "Product",
            "offers": {"@type": "Offer", "price": "9.00"}}</script>"#;
        assert!(kind(sold, None, None).product);
        let body = r#"<body itemscope itemtype="http://schema.org/Product"><p>x</p></body>"#;
        assert!(kind(body, None, None).product);
        let property = r#"<div itemprop="item" itemscope itemtype="https://schema.org/Product">"#;
        assert_eq!(kind(property, None, None), article);
        let declared = r#"<meta property="og:type" content="article">"#;
        assert!(kind(declared, None, None).article);
        let plain = r#"<script type="application/ld+json">{"@type": "Article"}</script>"#;
        assert!(kind(plain, None, None).article);
        let website = format!(r#"<meta property="og:type" content="website">{plain}"#);
        assert_eq!(kind(&website, None, None), article);
        let posting = r#"<script type="application/ld+json">{"@type": "BlogPosting"}</script>"#;
        assert!(kind(posting, None, None).article);
        let body = r#"<body itemscope itemtype="https://schema.org/NewsArticle"><p>x</p></body>"#;
        assert!(kind(body, None, None).article);
        let reference = r#"<script type="application/ld+json">{"@type": "TechArticle"}</script>"#;
        assert_eq!(kind(reference, None, None), article);
    }
}
