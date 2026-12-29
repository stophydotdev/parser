use std::sync::LazyLock;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, AhoCorasickKind};

use super::{forum, product};

pub(super) const COMMENTS: u32 = 1;
pub(super) const SHARE: u32 = 1 << 1;
pub(super) const RELATED: u32 = 1 << 2;
pub(super) const PROMO: u32 = 1 << 3;
pub(super) const AD: u32 = 1 << 4;
pub(super) const NAV: u32 = 1 << 5;
pub(super) const CHROME: u32 = 1 << 6;
pub(super) const MODAL: u32 = 1 << 7;
pub(super) const HIDDEN: u32 = 1 << 8;
/// A line about the text, such as its author, date or tags.
pub(super) const META: u32 = 1 << 9;
pub(super) const CAPTION: u32 = 1 << 10;
pub(super) const POSITIVE: u32 = 1 << 11;
pub(super) const NEGATIVE: u32 = 1 << 12;
pub(super) const BODY: u32 = 1 << 13;
pub(super) const EXAMPLE: u32 = 1 << 26;
/// A cookie or consent notice, by its name.
pub(super) const CONSENT: u32 = 1 << 27;
/// The header of something: a page, a section or a card.
pub(super) const HEADER: u32 = 1 << 28;
const SUBJECT: u32 = 1 << 14;
const PART: u32 = 1 << 15;

/// Signals that mark an element as page furniture rather than content.
pub(super) const JUNK: u32 =
    COMMENTS | SHARE | RELATED | PROMO | AD | NAV | CHROME | MODAL | HIDDEN;

#[derive(Clone, Copy)]
pub(super) enum Bound {
    /// Whole word: bounded on both sides by punctuation, a case change or the token's edge.
    Word,
    /// Bounded on the left only, so `comment` also matches `commentlist`.
    Prefix,
    /// Anywhere in the token.
    Anywhere,
    /// The whole token.
    Whole,
}

use Bound::{Anywhere, Prefix, Whole, Word};

/// A word in a `class` or `id` value, how it must be bounded, and the signals it gives.
pub(super) type Keyword = (&'static str, Bound, u32);

const KEYWORDS: &[Keyword] = &[
    ("comment", Word, COMMENTS),
    ("comments", Word, COMMENTS),
    ("commentlist", Word, COMMENTS),
    ("commentform", Word, COMMENTS),
    ("commentbox", Word, COMMENTS),
    ("disqus", Anywhere, COMMENTS),
    ("respond", Word, COMMENTS),
    ("replies", Word, COMMENTS),
    ("share", Prefix, SHARE),
    ("sharing", Word, SHARE),
    ("social", Prefix, SHARE),
    ("sharedaddy", Anywhere, SHARE),
    ("sharethis", Anywhere, SHARE),
    ("addtoany", Anywhere, SHARE),
    ("a2a", Word, SHARE),
    ("related", Prefix, RELATED),
    ("recommend", Prefix, RELATED),
    ("popular", Prefix, RELATED),
    ("trending", Word, RELATED),
    ("mostread", Word, RELATED),
    ("most-read", Anywhere, RELATED),
    ("readnext", Word, RELATED),
    ("read-next", Anywhere, RELATED),
    ("upnext", Word, RELATED),
    ("up-next", Anywhere, RELATED),
    ("outbrain", Anywhere, RELATED),
    ("taboola", Anywhere, RELATED),
    ("zergnet", Anywhere, RELATED),
    ("more-stories", Anywhere, RELATED),
    ("morestories", Anywhere, RELATED),
    ("you-may-like", Anywhere, RELATED),
    ("newsletter", Prefix, PROMO),
    ("subscri", Prefix, PROMO),
    ("signup", Word, PROMO),
    ("sign-up", Anywhere, PROMO),
    ("optin", Word, PROMO),
    ("opt-in", Anywhere, PROMO),
    ("promo", Prefix, PROMO),
    ("cta", Word, PROMO),
    ("ad", Word, AD),
    ("ads", Word, AD),
    ("adv", Word, AD),
    ("advert", Prefix, AD),
    ("adsense", Word, AD),
    ("adslot", Word, AD),
    ("adunit", Word, AD),
    ("adsbygoogle", Anywhere, AD),
    ("dfp", Word, AD),
    ("sponsor", Prefix, AD),
    ("nav", Word, NAV),
    ("navs", Word, NAV),
    ("navbar", Word, NAV),
    ("navigation", Word, NAV),
    ("subnav", Word, NAV),
    ("menu", Prefix, NAV),
    ("breadcrumb", Prefix, NAV),
    ("pagination", Word, NAV),
    ("pager", Word, NAV),
    ("toolbar", Word, NAV),
    ("skip", Word, NAV),
    ("skiplink", Word, NAV),
    ("topbar", Word, NAV),
    ("header", Word, CHROME | HEADER),
    ("masthead", Word, CHROME),
    ("footer", Prefix, CHROME),
    ("sidebar", Prefix, CHROME),
    ("widget", Prefix, CHROME),
    ("rail", Word, CHROME),
    ("banner", Word, CHROME),
    ("modal", Prefix, MODAL),
    ("popup", Prefix, MODAL),
    ("pop-up", Anywhere, MODAL),
    ("overlay", Word, MODAL),
    ("cookie", Prefix, MODAL | CONSENT),
    ("consent", Word, MODAL | CONSENT),
    ("gdpr", Anywhere, MODAL | CONSENT),
    ("onetrust", Anywhere, MODAL | CONSENT),
    ("interstitial", Anywhere, MODAL),
    ("hidden", Whole, HIDDEN),
    ("hide", Whole, HIDDEN),
    ("is-hidden", Whole, HIDDEN),
    ("u-hidden", Whole, HIDDEN),
    ("invisible", Whole, HIDDEN),
    ("sr-only", Whole, HIDDEN),
    ("visually-hidden", Whole, HIDDEN),
    ("visuallyhidden", Whole, HIDDEN),
    ("screen-reader-text", Whole, HIDDEN),
    ("screen-reader-only", Whole, HIDDEN),
    ("element-invisible", Whole, HIDDEN),
    ("offscreen", Whole, HIDDEN),
    ("show-for-sr", Whole, HIDDEN),
    ("byline", Word, META),
    ("bylines", Word, META),
    ("author", Word, META),
    ("authors", Word, META),
    ("authorbio", Word, META),
    ("authorbox", Word, META),
    ("authorinfo", Word, META),
    ("authorname", Word, META),
    ("dateline", Word, META),
    ("date", Word, META),
    ("timestamp", Word, META),
    ("meta", Word, META),
    ("tags", Word, META),
    ("tagged", Word, META),
    ("categories", Word, META),
    ("keywords", Word, META),
    ("caption", Prefix, CAPTION),
    ("credit", Prefix, CAPTION),
    ("media", Word, NEGATIVE),
    ("contact", Word, NEGATIVE),
    ("scroll", Word, NEGATIVE),
    ("shopping", Word, NEGATIVE),
    ("skyscraper", Word, NEGATIVE),
    ("shoutbox", Word, NEGATIVE),
    ("combx", Word, NEGATIVE),
    ("example", Word, EXAMPLE),
    ("article", Prefix, POSITIVE | SUBJECT),
    ("post", Word, POSITIVE | SUBJECT),
    ("entry", Word, POSITIVE | SUBJECT),
    ("story", Prefix, POSITIVE | SUBJECT),
    ("blog", Prefix, POSITIVE | SUBJECT),
    ("main", Word, POSITIVE | SUBJECT),
    ("content", Prefix, POSITIVE | SUBJECT | PART),
    ("body", Word, POSITIVE | PART),
    ("text", Word, POSITIVE | PART),
    ("copy", Word, PART),
    ("prose", Word, POSITIVE | PART),
    ("hentry", Word, POSITIVE),
    ("h-entry", Anywhere, POSITIVE),
    ("page", Word, POSITIVE),
    ("markdown", Word, POSITIVE),
    ("richtext", Word, POSITIVE | BODY),
    ("rich-text", Anywhere, POSITIVE | BODY),
    ("wysiwyg", Anywhere, POSITIVE | BODY),
    ("mw-parser-output", Anywhere, POSITIVE | BODY),
];

static ALL_KEYWORDS: LazyLock<Vec<Keyword>> = LazyLock::new(|| {
    KEYWORDS
        .iter()
        .copied()
        .chain(forum::keywords())
        .chain(product::keywords())
        .collect()
});

static MATCHER: LazyLock<Option<AhoCorasick>> = LazyLock::new(|| {
    AhoCorasickBuilder::new()
        .ascii_case_insensitive(true)
        .kind(Some(AhoCorasickKind::DFA))
        .build(ALL_KEYWORDS.iter().map(|(word, _, _)| word))
        .ok()
});

const UNSIGNALLED: &[&[u8]] = &[b"tag-", b"category-", b"postid-"];

/// Classifies an element by the words in its `class` or `id` value.
pub(super) fn signals(value: &[u8]) -> u32 {
    let Some(matcher) = MATCHER.as_ref() else {
        return 0;
    };
    let mut signals = 0;
    let mut token = Token::default();
    for matched in matcher.find_overlapping_iter(value) {
        let (start, end) = (matched.start(), matched.end());
        if token.end <= start {
            signals |= token.finish();
            let from = value[..start]
                .iter()
                .rposition(u8::is_ascii_whitespace)
                .map_or(0, |space| space + 1);
            let to = value[end..]
                .iter()
                .position(u8::is_ascii_whitespace)
                .map_or(value.len(), |length| end + length);
            token = Token {
                start: from,
                end: to,
                skipped: UNSIGNALLED.iter().any(|prefix| {
                    to - from >= prefix.len()
                        && value[from..from + prefix.len()].eq_ignore_ascii_case(prefix)
                }),
                ..Token::default()
            };
        }
        let (_, bound, bits) = ALL_KEYWORDS[matched.pattern().as_usize()];
        let text = &value[token.start..token.end];
        if !token.skipped && bounded(text, start - token.start, end - token.start, bound) {
            token.add(start, bits);
        }
    }
    signals |= token.finish();
    if signals & (JUNK | CAPTION) != 0 {
        signals |= NEGATIVE;
    }
    signals
}

/// The signals found so far in one whitespace-separated token.
#[derive(Default)]
struct Token {
    start: usize,
    end: usize,
    skipped: bool,
    found: u32,
    subject: Option<usize>,
    compound: bool,
}

impl Token {
    fn add(&mut self, at: usize, bits: u32) {
        self.found |= bits;
        if bits & PART != 0 && self.subject.is_some_and(|subject| subject < at) {
            self.compound = true;
        }
        if bits & SUBJECT != 0 && self.subject.is_none() {
            self.subject = Some(at);
        }
    }

    fn finish(&self) -> u32 {
        let body = if self.compound && self.found & JUNK == 0 {
            BODY
        } else {
            0
        };
        (self.found | body) & !(SUBJECT | PART)
    }
}

fn bounded(token: &[u8], start: usize, end: usize, bound: Bound) -> bool {
    let left = || {
        start == 0
            || !token[start - 1].is_ascii_alphanumeric()
            || (token[start].is_ascii_uppercase() && !token[start - 1].is_ascii_uppercase())
    };
    let right = || {
        end == token.len()
            || !token[end].is_ascii_alphabetic()
            || (token[end].is_ascii_uppercase() && token[end - 1].is_ascii_lowercase())
    };
    match bound {
        Word => left() && right(),
        Prefix => left(),
        Anywhere => true,
        Whole => start == 0 && end == token.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_words_across_separators_and_case_changes() {
        assert_ne!(signals(b"post-comments") & COMMENTS, 0);
        assert_ne!(signals(b"relatedPosts") & RELATED, 0);
        assert_ne!(signals(b"ad-slot") & AD, 0);
        assert_eq!(signals(b"header-load") & AD, 0);
        assert_eq!(signals(b"reading") & AD, 0);
        assert_eq!(signals(b"commentary") & COMMENTS, 0);
        assert_ne!(signals(b"entry-content") & BODY, 0);
        assert_ne!(signals(b"articleBody") & BODY, 0);
        assert_eq!(signals(b"content-body-footer") & BODY, 0);
        assert_eq!(signals(b"hidden-xs") & HIDDEN, 0);
        assert_ne!(signals(b"sr-only") & HIDDEN, 0);
        assert_eq!(signals(b"author") & NEGATIVE, 0);
        assert_eq!(signals(b"post type-post tag-social category-ads"), POSITIVE);
    }
}
