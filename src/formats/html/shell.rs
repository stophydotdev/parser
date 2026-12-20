use super::parse::{DROPPED, Document, HIDDEN};
use super::tag::Tag;

pub(super) fn mount(tag: Tag, name: &[u8], id: Option<&[u8]>) -> bool {
    name.eq_ignore_ascii_case(b"app-root")
        || (matches!(tag, Tag::Div | Tag::Main)
            && id.is_some_and(|id| {
                [
                    "root",
                    "app",
                    "app-root",
                    "react-root",
                    "__next",
                    "__nuxt",
                    "___gatsby",
                    "svelte",
                ]
                .iter()
                .any(|value| id.trim_ascii().eq_ignore_ascii_case(value.as_bytes()))
            }))
}

pub(super) fn bundle(src: &[u8]) -> bool {
    let path = src
        .split(|b| matches!(b, b'?' | b'#'))
        .next()
        .unwrap_or_default();
    let Some(stem) = path.strip_suffix(b".js") else {
        return false;
    };
    let hash = stem
        .rsplit(|b| matches!(b, b'.' | b'-' | b'/'))
        .next()
        .unwrap_or_default();
    stem.ends_with(b"bundle") || (hash.len() >= 6 && hash.iter().all(u8::is_ascii_hexdigit))
}

fn notice(text: &str) -> bool {
    let text = text.trim_end_matches(['.', '…', '!']).trim_end();
    ["loading", "please wait"]
        .iter()
        .any(|label| text.eq_ignore_ascii_case(label))
        || ["please enable javascript", "javascript is required"]
            .iter()
            .any(|prefix| {
                text.get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            })
}

pub(super) const SHORT: usize = 32;

pub(super) fn visible_chars(document: &Document) -> usize {
    let mut count = 0;
    let mut index = 1;
    let mut space = false;
    while let Some(node) = document.nodes.get(index) {
        if node.flags & (HIDDEN | DROPPED) != 0 {
            index = node.end as usize;
            continue;
        }
        index += 1;
        if node.tag == Tag::Img && !node.value.is_empty() {
            return SHORT + 1;
        }
        if node.tag != Tag::Text || node.flags & super::parse::SPACE != 0 {
            space |= node.tag.is_block() || node.tag == Tag::Text;
            continue;
        }
        let text = document.str(node.value);
        if notice(text.trim()) {
            continue;
        }
        for c in text.chars() {
            if c.is_whitespace() {
                space = true;
            } else {
                count += 1 + usize::from(space && count > 0);
                if count > SHORT {
                    return count;
                }
                space = false;
            }
        }
    }
    count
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
            assert_eq!(visible_chars(&parse(html, false).unwrap()), 0, "{html}");
        }
        assert!(visible_chars(&parse("<p>Loading the news</p>", false).unwrap()) > 0);
        assert!(visible_chars(&parse("<div>Hi</div><script>app()</script>", false).unwrap()) > 0);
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
