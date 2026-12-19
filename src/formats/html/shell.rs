use super::parse::{DROPPED, Document, HIDDEN};
use super::tag::Tag;

/// Text a page shows while its scripts load.
const NOTICES: [&str; 2] = ["loading", "please wait"];

/// Whether the page has text a reader sees without running its scripts: any text outside
/// `<script>`, `<style>`, `<template>` and `<noscript>`, except a lone loading notice.
pub(super) fn readable(document: &Document) -> bool {
    let mut index = 1;
    while let Some(node) = document.nodes.get(index) {
        if node.flags & (HIDDEN | DROPPED) != 0 {
            index = node.end as usize;
            continue;
        }
        index += 1;
        if node.tag != Tag::Text {
            continue;
        }
        let text = document
            .str(node.value)
            .trim()
            .trim_end_matches(['.', '\u{2026}', '!'])
            .trim_end();
        if !text.is_empty()
            && !NOTICES
                .iter()
                .any(|notice| text.eq_ignore_ascii_case(notice))
        {
            return true;
        }
    }
    false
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
            "<div hidden>Placeholder</div><script src=app.js></script>",
        ] {
            assert!(!readable(&parse(html, false).unwrap()), "{html}");
        }
        assert!(readable(&parse("<p>Loading the news</p>", false).unwrap()));
        assert!(readable(
            &parse("<div>Hi</div><script>app()</script>", false).unwrap()
        ));
    }

    #[test]
    fn data_scripts_do_not_run() {
        let page = |kind: &str| {
            parse(&format!("<script{kind}>x</script>"), false)
                .unwrap()
                .scripts
        };
        assert!(page(""));
        assert!(page(" type=module"));
        assert!(page(" type='text/javascript'"));
        assert!(!page(" type='application/json'"));
        assert!(!page(" type='application/ld+json'"));
    }
}
