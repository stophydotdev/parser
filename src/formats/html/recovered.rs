use serde_json::Value;

use super::metadata::is_a;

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

/// The first JSON-LD article's `headline` and `articleBody` as an HTML document, for pages
/// whose scripts write the text the body lacks. A body in HTML is kept as it is; plain text
/// keeps its paragraphs.
pub(super) fn article(items: &[Value]) -> Option<String> {
    let item = items.iter().find(|item| {
        is_a(item, &ARTICLES)
            && item["articleBody"]
                .as_str()
                .is_some_and(|body| !body.trim().is_empty())
    })?;
    let body = item["articleBody"].as_str()?;
    let mut html = String::with_capacity(body.len() + 64);
    if let Some(headline) = item["headline"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    {
        html.push_str("<h1>");
        escape(headline, &mut html);
        html.push_str("</h1>");
    }
    if is_html(body) {
        html.push_str(body);
    } else {
        for paragraph in body.split("\n\n").filter(|text| !text.trim().is_empty()) {
            html.push_str("<p>");
            escape(paragraph, &mut html);
            html.push_str("</p>");
        }
    }
    Some(html)
}

fn escape(text: &str, html: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            _ => html.push(ch),
        }
    }
}

/// Whether a body is HTML: it closes an element or breaks a line, as markup does and prose
/// that mentions `<T>` does not.
fn is_html(text: &str) -> bool {
    text.split('<').skip(1).any(|tag| {
        let tag = tag.trim_start_matches('/');
        let name_length = tag.bytes().take_while(u8::is_ascii_alphanumeric).count();
        name_length > 0 && tag[name_length..].starts_with(['>', ' ', '/'])
    }) && (text.contains("</") || text.contains("<br") || text.contains("<BR"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recovered(json: &str) -> Option<String> {
        let items: Vec<Value> = vec![serde_json::from_str(json).ok()?];
        article(&items)
    }

    #[test]
    fn reads_plain_and_html_article_bodies() {
        assert_eq!(
            recovered(
                r#"{"@type":"NewsArticle","headline":"Rain & <wind>","articleBody":"Use <T> here.\n\nSecond"}"#
            )
            .as_deref(),
            Some("<h1>Rain &amp; &lt;wind&gt;</h1><p>Use &lt;T&gt; here.</p><p>Second</p>")
        );
        assert_eq!(
            recovered(r#"{"@type":["BlogPosting"],"articleBody":"<p>One <b>two</b></p>"}"#)
                .as_deref(),
            Some("<p>One <b>two</b></p>")
        );
    }

    #[test]
    fn ignores_other_types_and_empty_bodies() {
        assert_eq!(recovered(r#"{"@type":"Product","articleBody":"x"}"#), None);
        assert_eq!(recovered(r#"{"@type":"Article","articleBody":"  "}"#), None);
        assert_eq!(recovered(r#"{"@type":"Article"}"#), None);
    }
}
