use super::parse::{DROPPED, Document};
use super::tag::Tag;

/// Text a page shows while its scripts load.
const NOTICES: [&str; 2] = ["loading", "please wait"];

/// Whether the page has text a reader sees without running its scripts: any text outside
/// `<script>`, `<style>`, `<template>` and `<noscript>`, except a lone loading notice.
pub(super) fn readable(document: &Document) -> bool {
    document.nodes.iter().any(|node| {
        if node.tag != Tag::Text || node.flags & DROPPED != 0 {
            return false;
        }
        let text = document
            .str(node.value)
            .trim()
            .trim_end_matches(['.', '\u{2026}', '!'])
            .trim_end();
        !text.is_empty()
            && !NOTICES
                .iter()
                .any(|notice| text.eq_ignore_ascii_case(notice))
    })
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn loading_notices_and_hidden_markup_are_not_readable() {
        for html in [
            "<html><body><div id=root></div><script>app()</script></body></html>",
            "<body><p>Loading...</p><noscript>Enable JavaScript</noscript></body>",
            "<body><span>Please wait\u{2026}</span><template><p>x</p></template></body>",
            "<style>p{}</style><p> </p>",
        ] {
            assert!(!readable(&parse(html, false)), "{html}");
        }
        assert!(readable(&parse("<p>Loading the news</p>", false)));
        assert!(readable(&parse(
            "<div>Hi</div><script>app()</script>",
            false
        )));
    }

    #[test]
    fn data_scripts_do_not_run() {
        let page = |kind: &str| parse(&format!("<script{kind}>x</script>"), false).scripts;
        assert!(page(""));
        assert!(page(" type=module"));
        assert!(page(" type='text/javascript'"));
        assert!(!page(" type='application/json'"));
        assert!(!page(" type='application/ld+json'"));
    }
}
