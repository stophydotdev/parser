use serde_json::Value;

use super::metadata::is_a;
use crate::model::Block;
use crate::render::{Emphasis, Inline};

/// Schema.org types whose `articleBody` holds the text a page shows.
const ARTICLES: [&str; 10] = [
    "Article",
    "NewsArticle",
    "BlogPosting",
    "Report",
    "TechArticle",
    "ScholarlyArticle",
    "AnalysisNewsArticle",
    "OpinionNewsArticle",
    "ReportageNewsArticle",
    "LiveBlogPosting",
];

/// The first JSON-LD article's `headline` and `articleBody` as blocks, for pages whose
/// scripts write the text the body lacks. A body in HTML converts as HTML; plain text keeps
/// its paragraphs.
pub(super) fn article(items: &[Value]) -> Option<Vec<Block>> {
    let item = items.iter().find(|item| {
        is_a(item, &ARTICLES)
            && item["articleBody"]
                .as_str()
                .is_some_and(|body| !body.trim().is_empty())
    })?;
    let body = item["articleBody"].as_str()?;
    let mut blocks = Vec::new();
    if let Some(headline) = item["headline"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    {
        blocks.push(Block::Heading {
            level: 1,
            text: inline(headline),
        });
    }
    if is_html(body) {
        blocks.extend(super::fragment(body));
    } else {
        blocks.extend(
            body.split("\n\n")
                .map(inline)
                .filter(|text| !text.is_empty())
                .map(Block::Paragraph),
        );
    }
    Some(blocks)
}

fn inline(text: &str) -> String {
    let mut inline = Inline::default();
    inline.text(text, Emphasis::default());
    inline.finish()
}

fn is_html(text: &str) -> bool {
    text.split('<').skip(1).any(|tag| {
        tag.starts_with(|first: char| first.is_ascii_alphabetic() || first == '/')
            && tag.contains('>')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::markdown;

    fn recovered(json: &str) -> Option<String> {
        let items: Vec<Value> = vec![serde_json::from_str(json).ok()?];
        article(&items).map(|blocks| markdown(&blocks))
    }

    #[test]
    fn reads_plain_and_html_article_bodies() {
        assert_eq!(
            recovered(
                r#"{"@type":"NewsArticle","headline":"Rain *returns*","articleBody":"First.\n\nSecond line"}"#
            )
            .as_deref(),
            Some("# Rain \\*returns\\*\n\nFirst.\n\nSecond line")
        );
        assert_eq!(
            recovered(r#"{"@type":["BlogPosting"],"articleBody":"<p>One <b>two</b></p><p>3</p>"}"#)
                .as_deref(),
            Some("One **two**\n\n3")
        );
    }

    #[test]
    fn ignores_other_types_and_empty_bodies() {
        assert_eq!(recovered(r#"{"@type":"Product","articleBody":"x"}"#), None);
        assert_eq!(recovered(r#"{"@type":"Article","articleBody":"  "}"#), None);
        assert_eq!(recovered(r#"{"@type":"Article"}"#), None);
    }
}
