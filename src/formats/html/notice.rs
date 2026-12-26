use std::sync::LazyLock;

use aho_corasick::{AhoCorasick, AhoCorasickKind};

use super::classify::{BODY, CHROME, CONSENT, MODAL};
use super::parse::{ARTICLE_BODY, DROPPED, Document, HIDDEN, ROLE_CHROME, ROLE_MAIN};
use super::section::repeats_title;
use super::tag::Tag;

/// A notice holds at most this many characters for each time it names cookies or consent, so
/// a wrapper around a whole page is not one because of its class and a link to a policy.
const CHARS_PER_MENTION: u32 = 400;

/// An element that only looks like a header, dialog or menu is not read for a notice when it
/// holds more nodes than this, though the elements inside it are.
const UNNAMED_NODES: u32 = 128;

/// What a notice is about, then what it asks or says, in lowercase, in the languages of large
/// sites. The first [`SUBJECTS`] entries are the subjects.
const PHRASES: &[&str] = &[
    "cookie",
    "consent",
    "privacy",
    "accept",
    "agree",
    "reject",
    "got it",
    "learn more",
    "analy",
    "preferences",
    "partners",
    "on your device",
    "we use",
    "uses cookies",
    "akzeptieren",
    "zustimmen",
    "verwende",
    "accepter",
    "utilis",
    "aceptar",
    "utiliza",
    "accett",
    "aceitar",
    "accepteren",
];
const SUBJECTS: usize = 3;

static MATCHER: LazyLock<Option<AhoCorasick>> = LazyLock::new(|| {
    AhoCorasick::builder()
        .ascii_case_insensitive(true)
        .kind(Some(AhoCorasickKind::DFA))
        .build(PHRASES)
        .ok()
});

/// What one subtree says, while looking for notices.
#[derive(Clone, Copy, Default)]
struct Said {
    chars: u32,
    mentions: u32,
    cookies: bool,
    asks: bool,
    holds_page: bool,
}

/// Whether the page's title says that it is about cookies or consent.
pub(super) fn is_subject(document: &Document) -> bool {
    let title = document.str(document.title).to_lowercase();
    title.contains("cookie") || title.contains("consent")
}

/// Drops the page's cookie and consent notices, however much of the page's text they hold: an
/// element that its class, id or role marks as one, and whose text asks about cookies. An
/// element that holds the page's main element, article or title is not a notice, nor, on a page
/// about cookies, is one inside its main element.
pub(super) fn drop_all(document: &mut Document) {
    let about = is_subject(document);
    let mut index = 1;
    while index < document.nodes.len() {
        let node = document.nodes[index];
        let own_content = about && (node.tag == Tag::Main || node.flags & ROLE_MAIN != 0);
        if node.flags & (HIDDEN | DROPPED) != 0 || own_content {
            index = node.end as usize;
        } else if is_candidate(node.tag, node.flags)
            && (node.flags & CONSENT != 0
                || (node.end - index as u32 <= UNNAMED_NODES && names_cookies(document, index)))
        {
            drop_inside(document, index);
            index = node.end as usize;
        } else {
            index += 1;
        }
    }
}

fn is_candidate(tag: Tag, flags: u32) -> bool {
    !matches!(
        tag,
        Tag::Text | Tag::Html | Tag::Body | Tag::Main | Tag::Article
    ) && (tag == Tag::Dialog || flags & (CONSENT | MODAL | CHROME | ROLE_CHROME) != 0)
}

/// Whether any text inside the element holds "cookie", in either case of its first letter.
fn names_cookies(document: &Document, index: usize) -> bool {
    let inside = &document.nodes[index..document.nodes[index].end as usize];
    inside.iter().any(|node| {
        node.tag == Tag::Text
            && node.value.end - node.value.start >= 6
            && memchr::memmem::find(document.str(node.value).as_bytes(), b"ookie").is_some()
    })
}

/// Drops the notices in the subtree at `root`, itself included, in one pass from its last node
/// to its first.
fn drop_inside(document: &mut Document, root: usize) {
    let Some(matcher) = MATCHER.as_ref() else {
        return;
    };
    let end = document.nodes[root].end as usize;
    let mut said = vec![Said::default(); end - root];
    for index in (root..end).rev() {
        let node = document.nodes[index];
        if node.flags & (HIDDEN | DROPPED) != 0 && node.tag != Tag::Button {
            continue;
        }
        let mut own = said[index - root];
        if node.tag == Tag::Text {
            let text = document.str(node.value);
            own.chars = text.len() as u32;
            for found in matcher.find_overlapping_iter(text) {
                let phrase = found.pattern().as_usize();
                own.mentions += u32::from(phrase < SUBJECTS);
                own.cookies |= phrase == 0;
                own.asks |= phrase >= SUBJECTS;
            }
        }
        own.holds_page |= matches!(node.tag, Tag::Main | Tag::Article)
            || node.flags & (ROLE_MAIN | ARTICLE_BODY | BODY) != 0
            || (node.tag == Tag::H1 && repeats_title(document, index as u32));
        let marked = is_candidate(node.tag, node.flags)
            && (node.flags & CONSENT != 0 || own.cookies)
            && own.mentions > 0
            && own.asks
            && !own.holds_page
            && own.chars <= CHARS_PER_MENTION * own.mentions;
        if marked {
            document.nodes[index].flags |= DROPPED;
            continue;
        }
        if index > root {
            let around = &mut said[node.parent as usize - root];
            around.chars += own.chars;
            around.mentions += own.mentions;
            around.cookies |= own.cookies;
            around.asks |= own.asks;
            around.holds_page |= own.holds_page;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    fn dropped(html: &str) -> usize {
        let mut document = parse(html, false).unwrap();
        drop_all(&mut document);
        let nodes = document.nodes.iter();
        nodes
            .filter(|node| node.flags & DROPPED != 0 && node.tag != Tag::Button)
            .count()
    }

    #[test]
    fn a_notice_is_marked_and_asks_about_cookies() {
        for notice in [
            "<div class=cookie-bar><p>We use cookies.</p><button>Accept</button></div>",
            "<div role=dialog><p>This site uses cookies.</p></div>",
            "<dialog open>Wir verwenden Cookies.</dialog>",
            "<div id=cmp-consent><h1>Your privacy</h1><p>Our partners read data.</p></div>",
        ] {
            assert_eq!(dropped(notice), 1, "{notice}");
        }
        for content in [
            "<div class=note><p>We use cookies.</p></div>",
            "<div class=cookie-card><h3>Oat cookies</h3><p>Crisp and thin.</p></div>",
            "<div role=dialog><p>Do you agree to the terms?</p></div>",
            "<div class=has-cookie-bar><main><p>We use cookies.</p></main></div>",
            "<title>Cookies</title><div class=cookies><h1>Cookies</h1><p>We use cookies.</p></div>",
            "<title>Cookies</title><main><div class=cookies>We use cookies.</div></main>",
        ] {
            assert_eq!(dropped(content), 0, "{content}");
        }
    }

    #[test]
    fn a_long_wrapper_named_after_cookies_is_not_a_notice() {
        let page = format!(
            "<div class=cookies-off><p>{}</p><a href=/c>Cookie policy, learn more</a></div>",
            "The valley had rain again. ".repeat(40)
        );
        assert_eq!(dropped(&page), 0);
    }
}
