use memchr::{memchr, memmem};

use super::forum::{POST_CHROME, THREAD};
use super::srcset;
use super::tag::Tag;
use super::{classify, shell};
use crate::ParseError;

/// A byte range of [`Document::text`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub(super) fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// Hidden by the `hidden` attribute, `aria-hidden` or an inline style.
pub(super) const HIDDEN: u32 = 1 << 16;
/// Content that a browser does not show as text, such as `<noscript>` or `<select>`.
pub(super) const DROPPED: u32 = 1 << 17;
/// `role="main"`.
pub(super) const ROLE_MAIN: u32 = 1 << 18;
/// A landmark role for navigation, banners, sidebars, dialogs or menus.
pub(super) const ROLE_CHROME: u32 = 1 << 19;
/// `itemprop="articleBody"`.
pub(super) const ARTICLE_BODY: u32 = 1 << 20;
/// A text node of only whitespace, kept without its characters.
pub(super) const SPACE: u32 = 1 << 21;
/// `role="presentation"` or `role="none"`.
pub(super) const PRESENTATION: u32 = 1 << 22;

#[derive(Clone, Copy, Debug)]
pub(super) struct Node {
    pub tag: Tag,
    pub flags: u32,
    pub parent: u32,
    /// One past the index of the last node in this node's subtree.
    pub end: u32,
    /// Text of a text node, `href` of a link, or `src` of an image.
    pub value: Span,
    /// Image `alt`, link `rel`, or code language.
    pub label: Span,
    name: u32,
    /// A hash of the `class` value's words, so elements styled alike compare equal.
    style: u32,
}

impl Node {
    /// Whether the element has this tag name, compared without case.
    pub(super) fn has_name(&self, name: &[u8]) -> bool {
        let tag = Tag::from_name(name);
        tag == self.tag && (tag != Tag::Other || self.name == name_hash(name))
    }

    /// Whether both elements have the same tag name.
    pub(super) fn same_name(&self, other: &Node) -> bool {
        self.tag == other.tag && self.name == other.name
    }

    /// Whether both elements have the same tag name and the same classes, or none.
    pub(super) fn same_style(&self, other: &Node) -> bool {
        self.same_name(other) && self.style == other.style
    }
}

/// A parsed page: nodes in document order, so every subtree is a contiguous range.
pub(super) struct Document {
    pub nodes: Vec<Node>,
    pub text: String,
    pub title: Span,
    pub base: Span,
    /// `lang` of the `<html>` element.
    pub language: Span,
    /// `<meta>` tags as key and content, in document order.
    pub meta: Vec<(Span, Span)>,
    /// `<link>` tags as `rel` and `href`, in document order.
    pub head_links: Vec<(Span, Span)>,
    /// `<link rel="alternate">` tags with an `hreflang`, as `hreflang` and `href`, in document
    /// order.
    pub alternates: Vec<(Span, Span)>,
    /// `href` of each `<link rel="alternate">` tag whose type is RSS or Atom, in document order.
    pub feeds: Vec<Span>,
    /// Contents of `<script type="application/ld+json">` elements, in document order.
    pub json_ld: Vec<Span>,
    /// Whether the page has a `<script>` that runs, rather than one that holds data.
    pub scripts: bool,
    pub app_shell: bool,
    /// `itemtype` of each microdata item that is not a property of another, in document order.
    pub item_types: Vec<Span>,
    /// Each node's attributes as a range of [`Document::attributes`], recorded only when
    /// selectors need them.
    pub attribute_ranges: Vec<(u32, u32)>,
    /// Attribute names, in lowercase, and values of every element, node after node.
    pub attributes: Vec<(Span, Span)>,
}

impl Document {
    pub(super) fn str(&self, span: Span) -> &str {
        self.text
            .get(span.start as usize..span.end as usize)
            .unwrap_or_default()
    }

    /// The attributes recorded for a node, as names and values.
    pub(super) fn attributes_of(&self, index: usize) -> impl Iterator<Item = (&str, &str)> {
        let (start, end) = self
            .attribute_ranges
            .get(index)
            .copied()
            .unwrap_or_default();
        self.attributes
            .get(start as usize..end as usize)
            .unwrap_or_default()
            .iter()
            .map(|&(name, value)| (self.str(name), self.str(value)))
    }

    /// The value of a recorded attribute, by its lowercase name.
    pub(super) fn attribute(&self, index: usize, wanted: &str) -> Option<&str> {
        self.attributes_of(index)
            .find_map(|(name, value)| (name == wanted).then_some(value))
    }
}

const MAX_DEPTH: usize = 400;
/// `<meta>` and `<link>` tags kept per page, so a page of tags cannot grow the metadata.
const MAX_HEAD_TAGS: usize = 512;
/// Elements and text nodes per page, far above the largest real pages, so a page of tiny tags
/// cannot take memory many times its size.
const MAX_NODES: usize = 1 << 22;
/// Attributes recorded per page for selectors, counting each element's as they are read.
const MAX_ATTRIBUTES: usize = 1 << 22;

/// Parses a page. With `record_attributes`, keeps every element's attributes in
/// [`Document::attributes`] for selector matching. A page past [`MAX_NODES`] or
/// [`MAX_ATTRIBUTES`] is [`ParseError::TooLarge`].
pub(super) fn parse(html: &str, record_attributes: bool) -> Result<Document, ParseError> {
    let mut parser = Parser {
        html,
        src: html.as_bytes(),
        document: Document {
            nodes: Vec::with_capacity((html.len() / 40).min(MAX_NODES)),
            text: String::with_capacity(html.len() / 4),
            title: Span::default(),
            base: Span::default(),
            language: Span::default(),
            meta: Vec::new(),
            head_links: Vec::new(),
            alternates: Vec::new(),
            feeds: Vec::new(),
            json_ld: Vec::new(),
            scripts: false,
            app_shell: false,
            item_types: Vec::new(),
            attribute_ranges: Vec::new(),
            attributes: Vec::new(),
        },
        record_attributes,
        stack: vec![0],
        dropped: 0,
        preformatted: 0,
        paragraphs: 0,
        anchors: 0,
        too_large: false,
    };
    parser.document.nodes.push(Node {
        tag: Tag::Root,
        flags: 0,
        parent: 0,
        end: 0,
        value: Span::default(),
        label: Span::default(),
        name: 0,
        style: 0,
    });
    if record_attributes {
        parser.document.attribute_ranges.push((0, 0));
    }
    parser.run();
    if parser.too_large {
        return Err(ParseError::TooLarge);
    }
    while parser.stack.len() > 1 {
        parser.pop();
    }
    let end = parser.document.nodes.len() as u32;
    parser.document.nodes[0].end = end;
    Ok(parser.document)
}

struct Parser<'a> {
    html: &'a str,
    src: &'a [u8],
    document: Document,
    record_attributes: bool,
    stack: Vec<u32>,
    dropped: usize,
    preformatted: usize,
    /// Open `<p>` and `<a>` elements, so most start tags skip the search for one to close.
    paragraphs: usize,
    anchors: usize,
    too_large: bool,
}

#[derive(Default)]
struct Attributes {
    class: Option<(usize, usize)>,
    id: Option<(usize, usize)>,
    role: Option<(usize, usize)>,
    style: Option<(usize, usize)>,
    itemprop: Option<(usize, usize)>,
    itemtype: Option<(usize, usize)>,
    data_controller: Option<(usize, usize)>,
    data_role: Option<(usize, usize)>,
    href: Option<(usize, usize)>,
    src: Option<(usize, usize)>,
    lazy_src: Option<(usize, usize)>,
    srcset: Option<(usize, usize)>,
    alt: Option<(usize, usize)>,
    aria_hidden: Option<(usize, usize)>,
    name: Option<(usize, usize)>,
    property: Option<(usize, usize)>,
    http_equiv: Option<(usize, usize)>,
    content: Option<(usize, usize)>,
    rel: Option<(usize, usize)>,
    hreflang: Option<(usize, usize)>,
    lang: Option<(usize, usize)>,
    kind: Option<(usize, usize)>,
    hidden: bool,
    /// Every attribute's name and value as byte ranges, collected only when they are recorded.
    all: Vec<((usize, usize), (usize, usize))>,
}

/// Whether a `<link>`'s `type` is RSS or Atom.
fn is_feed(kind: &[u8]) -> bool {
    let media = kind.split(|&byte| byte == b';').next().unwrap_or_default();
    [&b"application/rss+xml"[..], b"application/atom+xml"]
        .iter()
        .any(|feed| media.trim_ascii().eq_ignore_ascii_case(feed))
}

pub(super) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

impl Parser<'_> {
    fn run(&mut self) {
        let len = self.src.len();
        let mut text_start = 0;
        let mut scan = 0;
        while scan < len {
            if self.document.nodes.len() > MAX_NODES {
                self.too_large = true;
                return;
            }
            let Some(offset) = memchr(b'<', &self.src[scan..]) else {
                break;
            };
            let lt = scan + offset;
            let next = self.src.get(lt + 1).copied().unwrap_or(0);
            let after = self.src.get(lt + 2).copied().unwrap_or(0);
            let resume = if next.is_ascii_alphabetic() {
                self.text(text_start, lt);
                self.start_tag(lt)
            } else if next == b'/' && after.is_ascii_alphabetic() {
                self.text(text_start, lt);
                self.end_tag(lt)
            } else if next == b'!' {
                self.text(text_start, lt);
                self.declaration(lt)
            } else if next == b'?' || (next == b'/' && after != 0) {
                self.text(text_start, lt);
                self.skip_past(lt, b'>')
            } else {
                scan = lt + 1;
                continue;
            };
            text_start = resume;
            scan = resume;
        }
        self.text(text_start, len);
    }

    fn skip_past(&self, from: usize, byte: u8) -> usize {
        memchr(byte, &self.src[from..]).map_or(self.src.len(), |offset| from + offset + 1)
    }

    fn declaration(&mut self, lt: usize) -> usize {
        let rest = &self.src[lt..];
        if rest.starts_with(b"<!--") {
            if rest[4..].starts_with(b">") {
                return lt + 5;
            }
            if rest[4..].starts_with(b"->") {
                return lt + 6;
            }
            return memmem::find(&rest[4..], b"-->").map_or(self.src.len(), |end| lt + 4 + end + 3);
        }
        if rest.starts_with(b"<![CDATA[") {
            return memmem::find(rest, b"]]>").map_or(self.src.len(), |end| lt + end + 3);
        }
        self.skip_past(lt, b'>')
    }

    fn start_tag(&mut self, lt: usize) -> usize {
        let src = self.src;
        let len = src.len();
        let mut at = lt + 1;
        while at < len && !is_space(src[at]) && src[at] != b'/' && src[at] != b'>' {
            at += 1;
        }
        let name = &src[lt + 1..at];
        let tag = Tag::from_name(name);
        let mut attributes = Attributes::default();
        let mut self_closing = false;
        loop {
            while at < len && is_space(src[at]) {
                at += 1;
            }
            match src.get(at) {
                None => return len,
                Some(b'>') => {
                    at += 1;
                    break;
                }
                Some(b'/') => {
                    at += 1;
                    self_closing = src.get(at) == Some(&b'>');
                    continue;
                }
                Some(_) => self_closing = false,
            }
            let name_start = at;
            at += 1;
            while at < len && !is_space(src[at]) && !matches!(src[at], b'/' | b'>' | b'=') {
                at += 1;
            }
            let attribute = &src[name_start..at];
            while at < len && is_space(src[at]) {
                at += 1;
            }
            let mut value = (at, at);
            if src.get(at) == Some(&b'=') {
                at += 1;
                while at < len && is_space(src[at]) {
                    at += 1;
                }
                if let Some(&quote @ (b'"' | b'\'')) = src.get(at) {
                    let start = at + 1;
                    let Some(end) = memchr(quote, &src[start..]) else {
                        return len;
                    };
                    value = (start, start + end);
                    at = start + end + 1;
                } else {
                    let start = at;
                    while at < len && !is_space(src[at]) && src[at] != b'>' {
                        at += 1;
                    }
                    value = (start, at);
                }
            }
            if self.record_attributes {
                if self.document.attributes.len() + attributes.all.len() >= MAX_ATTRIBUTES {
                    self.too_large = true;
                    return len;
                }
                attributes
                    .all
                    .push(((name_start, name_start + attribute.len()), value));
            }
            attributes.record(attribute, value);
        }
        if let Some((start, end)) = attributes.itemtype
            && attributes.itemprop.is_none()
            && self.document.item_types.len() < MAX_HEAD_TAGS
        {
            let item_type = self.decoded(start, end, true);
            self.document.item_types.push(item_type);
        }
        match tag {
            Tag::Script => self.script(at, name, &attributes),
            Tag::Style | Tag::Xmp | Tag::Iframe | Tag::Noembed | Tag::Noframes | Tag::Textarea => {
                self.skip_raw(at, name)
            }
            Tag::Title => {
                let end = self.raw_end(at, name);
                if self.document.title.is_empty() {
                    self.document.title = self.decoded(at, end.0, false);
                }
                end.1
            }
            Tag::Plaintext => len,
            Tag::Svg | Tag::Math | Tag::Template if !self_closing => self.skip_nested(at, name),
            Tag::Svg | Tag::Math | Tag::Template | Tag::Head | Tag::Body => at,
            Tag::Html | Tag::Meta | Tag::Link => {
                self.head_tag(tag, &attributes);
                at
            }
            Tag::Base => {
                if let Some((start, end)) = attributes.href
                    && self.document.base.is_empty()
                {
                    self.document.base = self.decoded(start, end, true);
                }
                at
            }
            _ => {
                self.open(tag, name, &attributes, self_closing);
                at
            }
        }
    }

    /// Keeps a JSON-LD script's data, notes a script that runs, and skips past either.
    fn script(&mut self, at: usize, name: &[u8], attributes: &Attributes) -> usize {
        let kind = attributes
            .kind
            .map(|(start, end)| self.src[start..end].trim_ascii());
        let (content, resume) = self.raw_end(at, name);
        if !kind.is_some_and(|kind| kind.eq_ignore_ascii_case(b"application/ld+json")) {
            if kind.is_none_or(runs) {
                self.document.scripts = true;
                self.document.app_shell |= content - at >= 16 * 1024
                    || attributes.src.is_some_and(|(start, end)| {
                        kind.is_some_and(|k| k.eq_ignore_ascii_case(b"module"))
                            || shell::bundle(&self.src[start..end])
                    });
            }
            return resume;
        }
        if self.document.json_ld.len() < MAX_HEAD_TAGS {
            let from = self.document.text.len() as u32;
            self.document.text.push_str(&self.html[at..content]);
            let to = self.document.text.len() as u32;
            self.document.json_ld.push(Span {
                start: from,
                end: to,
            });
        }
        resume
    }

    /// Keeps what `<html>`, `<meta>` and `<link>` say about the page.
    fn head_tag(&mut self, tag: Tag, attributes: &Attributes) {
        match tag {
            Tag::Html => {
                if let Some((start, end)) = attributes.lang
                    && self.document.language.is_empty()
                {
                    self.document.language = self.decoded(start, end, true);
                }
            }
            Tag::Meta => {
                let key = attributes
                    .name
                    .or(attributes.property)
                    .or(attributes.itemprop)
                    .or(attributes.http_equiv);
                if let (Some(key), Some(content)) = (key, attributes.content)
                    && self.document.meta.len() < MAX_HEAD_TAGS
                {
                    let key = self.decoded(key.0, key.1, true);
                    let content = self.decoded(content.0, content.1, true);
                    self.document.meta.push((key, content));
                }
            }
            Tag::Link => {
                if let (Some(rel), Some(href)) = (attributes.rel, attributes.href)
                    && self.document.head_links.len() < MAX_HEAD_TAGS
                {
                    let rel = self.decoded(rel.0, rel.1, true);
                    let href = self.decoded(href.0, href.1, true);
                    self.document.head_links.push((rel, href));
                    let alternate = self
                        .document
                        .str(rel)
                        .split_ascii_whitespace()
                        .any(|token| token.eq_ignore_ascii_case("alternate"));
                    if !alternate {
                        return;
                    }
                    if attributes
                        .kind
                        .is_some_and(|(start, end)| is_feed(&self.src[start..end]))
                    {
                        self.document.feeds.push(href);
                    }
                    if let Some(hreflang) = attributes.hreflang {
                        let hreflang = self.decoded(hreflang.0, hreflang.1, true);
                        self.document.alternates.push((hreflang, href));
                    }
                }
            }
            _ => {}
        }
    }

    fn raw_end(&self, from: usize, name: &[u8]) -> (usize, usize) {
        let src = self.src;
        let mut at = from;
        while let Some(offset) = memchr(b'<', &src[at..]) {
            let start = at + offset + 2;
            if src.get(start - 1) != Some(&b'/') {
                at = start - 1;
                continue;
            }
            let end = start + name.len();
            if src.len() >= end
                && src[start..end].eq_ignore_ascii_case(name)
                && src
                    .get(end)
                    .is_none_or(|&byte| is_space(byte) || matches!(byte, b'/' | b'>'))
            {
                return (at + offset, self.skip_past(end, b'>'));
            }
            at = start;
        }
        (src.len(), src.len())
    }

    fn skip_raw(&self, from: usize, name: &[u8]) -> usize {
        self.raw_end(from, name).1
    }

    fn skip_nested(&self, from: usize, name: &[u8]) -> usize {
        let src = self.src;
        let mut depth = 1usize;
        let mut at = from;
        while let Some(offset) = memchr(b'<', &src[at..]) {
            let lt = at + offset;
            let closing = src.get(lt + 1) == Some(&b'/');
            let start = lt + 1 + usize::from(closing);
            let end = start + name.len();
            at = lt + 1;
            if src.len() < end
                || !src[start..end].eq_ignore_ascii_case(name)
                || src
                    .get(end)
                    .is_some_and(|&byte| !is_space(byte) && !matches!(byte, b'/' | b'>'))
            {
                continue;
            }
            let close = self.skip_past(end, b'>');
            if closing {
                depth -= 1;
                if depth == 0 {
                    return close;
                }
            } else if src.get(close.saturating_sub(2)) != Some(&b'/') {
                depth += 1;
            }
            at = close;
        }
        src.len()
    }

    fn end_tag(&mut self, lt: usize) -> usize {
        let src = self.src;
        let mut at = lt + 2;
        while at < src.len() && !is_space(src[at]) && src[at] != b'/' && src[at] != b'>' {
            at += 1;
        }
        let name = &src[lt + 2..at];
        let resume = self.skip_past(at, b'>');
        let tag = Tag::from_name(name);
        self.close(
            tag,
            if tag == Tag::Other {
                name_hash(name)
            } else {
                0
            },
        );
        resume
    }

    fn decoded(&mut self, start: usize, end: usize, attribute: bool) -> Span {
        let from = self.document.text.len() as u32;
        decode(&self.html[start..end], &mut self.document.text, attribute);
        Span {
            start: from,
            end: self.document.text.len() as u32,
        }
    }

    fn text(&mut self, start: usize, end: usize) {
        if start >= end || self.dropped > 0 {
            return;
        }
        let parent = self.top();
        if self.preformatted == 0 && self.src[start..end].iter().all(|&byte| is_space(byte)) {
            let last = self.document.nodes.len() - 1;
            if self.document.nodes[last].tag == Tag::Text
                && self.document.nodes[last].parent == parent
            {
                return;
            }
            self.push_text(parent, Span::default(), SPACE);
            return;
        }
        let span = self.decoded(start, end, false);
        self.push_text(parent, span, 0);
    }

    fn push_text(&mut self, parent: u32, value: Span, flags: u32) {
        let index = self.document.nodes.len() as u32;
        self.document.nodes.push(Node {
            tag: Tag::Text,
            flags,
            parent,
            end: index + 1,
            value,
            label: Span::default(),
            name: 0,
            style: 0,
        });
        if self.record_attributes {
            let at = self.document.attributes.len() as u32;
            self.document.attribute_ranges.push((at, at));
        }
    }

    fn top(&self) -> u32 {
        self.stack.last().copied().unwrap_or(0)
    }

    fn top_tag(&self) -> Tag {
        self.document.nodes[self.top() as usize].tag
    }

    fn pop(&mut self) {
        let Some(index) = self.stack.pop() else {
            return;
        };
        let end = self.document.nodes.len() as u32;
        let node = &mut self.document.nodes[index as usize];
        node.end = end;
        if node.flags & DROPPED != 0 {
            self.dropped -= 1;
        }
        match node.tag {
            Tag::Pre => self.preformatted -= 1,
            Tag::P => self.paragraphs -= 1,
            Tag::A => self.anchors -= 1,
            _ => {}
        }
    }

    fn pop_to(&mut self, depth: usize) {
        while self.stack.len() > depth.max(1) {
            self.pop();
        }
    }

    /// Finds the open element that `wanted` accepts, searching down to a `boundary` element.
    fn in_scope(
        &self,
        wanted: impl Fn(Tag) -> bool,
        boundary: impl Fn(Tag) -> bool,
    ) -> Option<usize> {
        for depth in (1..self.stack.len()).rev() {
            let tag = self.document.nodes[self.stack[depth] as usize].tag;
            if wanted(tag) {
                return Some(depth);
            }
            if boundary(tag) {
                return None;
            }
        }
        None
    }

    fn close_paragraph(&mut self) {
        if self.paragraphs == 0 {
            return;
        }
        if let Some(depth) = self.in_scope(
            |tag| tag == Tag::P,
            |tag| tag.is_scope() || tag == Tag::Button,
        ) {
            self.pop_to(depth);
        }
    }

    fn close_item(&mut self, items: &[Tag]) {
        for depth in (1..self.stack.len()).rev() {
            let tag = self.document.nodes[self.stack[depth] as usize].tag;
            if items.contains(&tag) {
                self.pop_to(depth);
                return;
            }
            if tag.is_special() && !matches!(tag, Tag::Address | Tag::Div | Tag::P) {
                return;
            }
        }
    }

    fn close_in_table(&mut self, targets: &[Tag]) {
        if let Some(depth) = self.in_scope(
            |tag| targets.contains(&tag),
            |tag| matches!(tag, Tag::Root | Tag::Html | Tag::Table | Tag::Template),
        ) {
            self.pop_to(depth);
        }
    }

    fn open(&mut self, tag: Tag, name: &[u8], attributes: &Attributes, self_closing: bool) {
        if tag.closes_paragraph() {
            self.close_paragraph();
        }
        match tag {
            Tag::Li => self.close_item(&[Tag::Li]),
            Tag::Dd | Tag::Dt => self.close_item(&[Tag::Dd, Tag::Dt]),
            _ if tag.is_heading() && self.top_tag().is_heading() => self.pop(),
            Tag::A if self.anchors > 0 => {
                if let Some(depth) = self.in_scope(|tag| tag == Tag::A, Tag::is_scope) {
                    self.pop_to(depth);
                }
            }
            Tag::Td | Tag::Th => self.close_in_table(&[Tag::Td, Tag::Th]),
            Tag::Tr => self.close_in_table(&[Tag::Tr]),
            Tag::Tbody | Tag::Thead | Tag::Tfoot => {
                self.close_in_table(&[Tag::Tbody, Tag::Thead, Tag::Tfoot]);
            }
            Tag::Option if self.top_tag() == Tag::Option => self.pop(),
            Tag::Optgroup => self.close_in_table(&[Tag::Option, Tag::Optgroup]),
            _ => {}
        }
        let parent = self.top();
        self.document.app_shell |= tag == Tag::Noscript
            || shell::mount(
                tag,
                name,
                attributes.id.map(|(start, end)| &self.src[start..end]),
            );
        let mut flags = attributes.flags(self.src, tag);
        if self.preformatted > 0 && !tag.is_block() {
            flags &= HIDDEN;
        }
        if tag.is_hidden_content()
            && !(tag == Tag::Button && self.in_scope(Tag::is_heading, Tag::is_scope).is_some())
        {
            flags |= DROPPED;
        }
        let (value, label) = self.values(tag, attributes);
        if self.record_attributes {
            self.record(attributes);
        }
        let index = self.document.nodes.len() as u32;
        self.document.nodes.push(Node {
            tag,
            flags,
            parent,
            end: index + 1,
            value,
            label,
            name: if tag == Tag::Other {
                name_hash(name)
            } else {
                0
            },
            style: attributes
                .class
                .map_or(0, |(start, end)| class_hash(&self.src[start..end])),
        });
        let opens = !tag.is_void() && !(self_closing && tag == Tag::Other);
        if opens && self.stack.len() < MAX_DEPTH {
            self.stack.push(index);
            if flags & DROPPED != 0 {
                self.dropped += 1;
            }
            match tag {
                Tag::Pre => self.preformatted += 1,
                Tag::P => self.paragraphs += 1,
                Tag::A => self.anchors += 1,
                _ => {}
            }
        }
    }

    fn record(&mut self, attributes: &Attributes) {
        let first = self.document.attributes.len() as u32;
        for &((name_start, name_end), (start, end)) in &attributes.all {
            let name = self.decoded(name_start, name_end, true);
            if let Some(name) = self
                .document
                .text
                .get_mut(name.start as usize..name.end as usize)
            {
                name.make_ascii_lowercase();
            }
            let value = self.decoded(start, end, true);
            self.document.attributes.push((name, value));
        }
        let last = self.document.attributes.len() as u32;
        self.document.attribute_ranges.push((first, last));
    }

    fn values(&mut self, tag: Tag, attributes: &Attributes) -> (Span, Span) {
        match tag {
            Tag::A | Tag::Area => {
                let href = attributes
                    .href
                    .map_or_else(Span::default, |(start, end)| self.decoded(start, end, true));
                let rel = attributes
                    .rel
                    .map_or_else(Span::default, |(start, end)| self.decoded(start, end, true));
                (href, rel)
            }
            Tag::Img => {
                let inline = |&(start, end): &(usize, usize)| {
                    srcset::is_data(&self.src[start..end]) || end == start
                };
                let set = |data| {
                    attributes.srcset.and_then(|(start, end)| {
                        srcset::largest(&self.src[start..end], data)
                            .map(|(from, to)| (start + from, start + to))
                    })
                };
                let source = set(false)
                    .or(attributes.lazy_src.filter(|range| !inline(range)))
                    .or(attributes.src.filter(|range| !inline(range)))
                    .or(attributes.src.filter(|&(start, end)| end > start))
                    .or(set(true));
                let source = source
                    .map_or_else(Span::default, |(start, end)| self.decoded(start, end, true));
                let alt = attributes
                    .alt
                    .map_or_else(Span::default, |(start, end)| self.decoded(start, end, true));
                (source, alt)
            }
            Tag::Pre | Tag::Code => {
                let html = self.html;
                let Some(name) = attributes
                    .class
                    .and_then(|(start, end)| language(&html[start..end]))
                else {
                    return (Span::default(), Span::default());
                };
                let from = self.document.text.len() as u32;
                self.document.text.push_str(name);
                let label = Span {
                    start: from,
                    end: self.document.text.len() as u32,
                };
                (Span::default(), label)
            }
            _ => (Span::default(), Span::default()),
        }
    }

    fn close(&mut self, tag: Tag, hash: u32) {
        match tag {
            Tag::Html | Tag::Body | Tag::Head => {}
            Tag::Br => self.open(Tag::Br, b"br", &Attributes::default(), false),
            Tag::P => self.close_paragraph(),
            Tag::Li => {
                if let Some(depth) = self.in_scope(
                    |tag| tag == Tag::Li,
                    |tag| tag.is_scope() || matches!(tag, Tag::Ol | Tag::Ul),
                ) {
                    self.pop_to(depth);
                }
            }
            _ if tag.is_heading() => {
                if let Some(depth) = self.in_scope(Tag::is_heading, Tag::is_scope) {
                    self.pop_to(depth);
                }
            }
            _ if tag.is_special() => {
                if let Some(depth) = self.in_scope(|open| open == tag, Tag::is_scope) {
                    self.pop_to(depth);
                }
            }
            _ => {
                for depth in (1..self.stack.len()).rev() {
                    let node = &self.document.nodes[self.stack[depth] as usize];
                    if node.tag == tag && node.name == hash {
                        self.pop_to(depth);
                        return;
                    }
                    if node.tag.is_special() {
                        return;
                    }
                }
            }
        }
    }
}

impl Attributes {
    fn record(&mut self, name: &[u8], value: (usize, usize)) {
        let mut lower = [0u8; 16];
        if name.len() > lower.len() {
            return;
        }
        for (to, from) in lower.iter_mut().zip(name) {
            *to = from.to_ascii_lowercase();
        }
        let slot = match &lower[..name.len()] {
            b"class" => &mut self.class,
            b"id" => &mut self.id,
            b"role" => &mut self.role,
            b"style" => &mut self.style,
            b"itemprop" => &mut self.itemprop,
            b"itemtype" => &mut self.itemtype,
            b"data-controller" => &mut self.data_controller,
            b"data-role" => &mut self.data_role,
            b"href" => &mut self.href,
            b"src" => &mut self.src,
            b"data-src" | b"data-lazy-src" | b"data-original" | b"data-lazy" => &mut self.lazy_src,
            b"srcset" | b"data-srcset" => &mut self.srcset,
            b"alt" => &mut self.alt,
            b"hidden" => {
                self.hidden = true;
                return;
            }
            b"aria-hidden" => &mut self.aria_hidden,
            b"name" => &mut self.name,
            b"property" => &mut self.property,
            b"http-equiv" => &mut self.http_equiv,
            b"content" => &mut self.content,
            b"rel" => &mut self.rel,
            b"hreflang" => &mut self.hreflang,
            b"lang" => &mut self.lang,
            b"type" => &mut self.kind,
            _ => return,
        };
        if slot.is_none() {
            *slot = Some(value);
        }
    }

    /// The signals in the element's attributes. A heading's `id` is an anchor made from its
    /// own text, so its words say nothing about the element.
    fn flags(&self, src: &[u8], tag: Tag) -> u32 {
        let value = |range: Option<(usize, usize)>| range.map(|(start, end)| &src[start..end]);
        let mut flags = 0;
        if let Some(class) = value(self.class) {
            flags |= classify::signals(class);
        }
        if let Some(id) = value(self.id).filter(|_| !tag.is_heading()) {
            flags |= classify::signals(id);
        }
        if self.hidden
            || value(self.aria_hidden).is_some_and(|hidden| hidden.eq_ignore_ascii_case(b"true"))
            || value(self.style).is_some_and(hides)
        {
            flags |= HIDDEN;
        }
        if let Some(role) = value(self.role) {
            let is = |name: &[u8]| role.eq_ignore_ascii_case(name);
            if is(b"main") {
                flags |= ROLE_MAIN;
            } else if is(b"presentation") || is(b"none") {
                flags |= PRESENTATION;
            } else if [
                &b"navigation"[..],
                b"menu",
                b"menubar",
                b"complementary",
                b"banner",
                b"contentinfo",
                b"search",
                b"dialog",
                b"alertdialog",
                b"toolbar",
                b"tablist",
            ]
            .into_iter()
            .any(is)
            {
                flags |= ROLE_CHROME;
            }
        }
        let itemprop = value(self.itemprop);
        if itemprop.is_some_and(|prop| prop.eq_ignore_ascii_case(b"articleBody")) {
            flags |= ARTICLE_BODY;
        }
        if value(self.itemtype).is_some_and(|kind| kind.ends_with(b"DiscussionForumPosting"))
            || value(self.data_controller) == Some(b"topic")
        {
            flags |= THREAD;
        }
        if itemprop == Some(b"interactionStatistic") || value(self.data_role) == Some(b"replyArea")
        {
            flags |= POST_CHROME;
        }
        flags
    }
}

/// Whether an inline style sets `display: none` or `visibility: hidden`.
fn hides(style: &[u8]) -> bool {
    let compact = |at: usize, wanted: &[u8]| {
        let mut chars = style[at..]
            .iter()
            .filter(|byte| !byte.is_ascii_whitespace())
            .map(u8::to_ascii_lowercase);
        wanted.iter().all(|&byte| chars.next() == Some(byte))
    };
    style.iter().enumerate().any(|(at, &byte)| {
        let byte = byte.to_ascii_lowercase();
        (byte == b'd' && compact(at, b"display:none"))
            || (byte == b'v' && compact(at, b"visibility:hidden"))
    })
}

/// Whether a `<script>` of this `type` runs code, as a classic script or a module does.
fn runs(kind: &[u8]) -> bool {
    let kind = kind.trim_ascii();
    kind.is_empty()
        || kind.eq_ignore_ascii_case(b"module")
        || kind.eq_ignore_ascii_case(b"text/javascript")
        || kind.eq_ignore_ascii_case(b"application/javascript")
}

fn class_hash(class: &[u8]) -> u32 {
    class
        .split(|&byte| is_space(byte))
        .filter(|word| !word.is_empty())
        .fold(1, |hash, word| {
            (hash ^ name_hash(word)).wrapping_mul(0x0100_0193)
        })
}

fn name_hash(name: &[u8]) -> u32 {
    name.iter().fold(0x811c_9dc5, |hash: u32, byte| {
        (hash ^ u32::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    })
}

fn language(class: &str) -> Option<&str> {
    class.split_ascii_whitespace().find_map(|token| {
        let name = ["language-", "lang-", "highlight-source-", "brush:"]
            .iter()
            .find_map(|prefix| token.strip_prefix(prefix))?;
        (!name.is_empty()
            && name.len() <= 24
            && name.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'#' | b'-' | b'_' | b'.')
            }))
        .then_some(name)
    })
}

/// Appends `raw` with its character references decoded.
fn decode(raw: &str, out: &mut String, attribute: bool) {
    let bytes = raw.as_bytes();
    let mut copied = 0;
    let mut at = 0;
    while let Some(offset) = memchr(b'&', &bytes[at..]) {
        let amp = at + offset;
        at = amp + 1;
        if let Some((replacement, used)) = reference(&raw[amp + 1..], attribute) {
            out.push_str(&raw[copied..amp]);
            match replacement {
                Replacement::Char(c) => out.push(c),
                Replacement::Str(text) => out.push_str(text),
            }
            at = amp + 1 + used;
            copied = at;
        }
    }
    out.push_str(&raw[copied..]);
}

enum Replacement {
    Char(char),
    Str(&'static str),
}

fn reference(rest: &str, attribute: bool) -> Option<(Replacement, usize)> {
    let bytes = rest.as_bytes();
    if bytes.first() == Some(&b'#') {
        let hex = matches!(bytes.get(1), Some(b'x' | b'X'));
        let digits_start = if hex { 2 } else { 1 };
        let mut value: u32 = 0;
        let mut at = digits_start;
        while let Some(&byte) = bytes.get(at) {
            let digit = match (hex, byte) {
                (_, b'0'..=b'9') => u32::from(byte - b'0'),
                (true, b'a'..=b'f') => u32::from(byte - b'a' + 10),
                (true, b'A'..=b'F') => u32::from(byte - b'A' + 10),
                _ => break,
            };
            value = value
                .saturating_mul(if hex { 16 } else { 10 })
                .saturating_add(digit);
            at += 1;
        }
        if at == digits_start {
            return None;
        }
        if bytes.get(at) == Some(&b';') {
            at += 1;
        }
        let c = match value {
            0x80..=0x9f => WINDOWS_1252_C1[(value - 0x80) as usize],
            0 => '\u{fffd}',
            _ => char::from_u32(value).unwrap_or('\u{fffd}'),
        };
        return Some((Replacement::Char(c), at));
    }
    let run = bytes
        .iter()
        .take(32)
        .position(|byte| !byte.is_ascii_alphanumeric())
        .unwrap_or(bytes.len().min(32));
    if run == 0 {
        return None;
    }
    if bytes.get(run) == Some(&b';')
        && let Some(text) = quick_xml::escape::resolve_html5_entity(&rest[..run])
    {
        return Some((Replacement::Str(text), run + 1));
    }
    for length in (2..=run.min(6)).rev() {
        let name = &rest[..length];
        if !is_legacy(name) {
            continue;
        }
        if attribute && (length < run || bytes.get(length) == Some(&b'=')) {
            return None;
        }
        return quick_xml::escape::resolve_html5_entity(name)
            .map(|text| (Replacement::Str(text), length));
    }
    None
}

fn is_legacy(name: &str) -> bool {
    matches!(
        name,
        "AElig"
            | "AMP"
            | "Aacute"
            | "Acirc"
            | "Agrave"
            | "Aring"
            | "Atilde"
            | "Auml"
            | "COPY"
            | "Ccedil"
            | "ETH"
            | "Eacute"
            | "Ecirc"
            | "Egrave"
            | "Euml"
            | "GT"
            | "Iacute"
            | "Icirc"
            | "Igrave"
            | "Iuml"
            | "LT"
            | "Ntilde"
            | "Oacute"
            | "Ocirc"
            | "Ograve"
            | "Oslash"
            | "Otilde"
            | "Ouml"
            | "QUOT"
            | "REG"
            | "THORN"
            | "Uacute"
            | "Ucirc"
            | "Ugrave"
            | "Uuml"
            | "Yacute"
            | "aacute"
            | "acirc"
            | "acute"
            | "aelig"
            | "agrave"
            | "amp"
            | "aring"
            | "atilde"
            | "auml"
            | "brvbar"
            | "ccedil"
            | "cedil"
            | "cent"
            | "copy"
            | "curren"
            | "deg"
            | "divide"
            | "eacute"
            | "ecirc"
            | "egrave"
            | "eth"
            | "euml"
            | "frac12"
            | "frac14"
            | "frac34"
            | "gt"
            | "iacute"
            | "icirc"
            | "iexcl"
            | "igrave"
            | "iquest"
            | "iuml"
            | "laquo"
            | "lt"
            | "macr"
            | "micro"
            | "middot"
            | "nbsp"
            | "not"
            | "ntilde"
            | "oacute"
            | "ocirc"
            | "ograve"
            | "ordf"
            | "ordm"
            | "oslash"
            | "otilde"
            | "ouml"
            | "para"
            | "plusmn"
            | "pound"
            | "quot"
            | "raquo"
            | "reg"
            | "sect"
            | "shy"
            | "sup1"
            | "sup2"
            | "sup3"
            | "szlig"
            | "thorn"
            | "times"
            | "uacute"
            | "ucirc"
            | "ugrave"
            | "uml"
            | "uuml"
            | "yacute"
            | "yen"
            | "yuml"
    )
}

const WINDOWS_1252_C1: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
];

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(raw: &str, attribute: bool) -> String {
        let mut out = String::new();
        decode(raw, &mut out, attribute);
        out
    }

    fn outline(html: &str) -> String {
        let document = parse(html, false).unwrap();
        let mut out = String::new();
        let mut open: Vec<u32> = Vec::new();
        for (index, node) in document.nodes.iter().enumerate().skip(1) {
            while open.last().is_some_and(|&end| end <= index as u32) {
                open.pop();
                out.push(')');
            }
            if node.tag == Tag::Text {
                out.push_str(document.str(node.value));
            } else {
                out.push_str(&format!("{:?}", node.tag).to_lowercase());
                out.push('(');
                open.push(node.end);
            }
        }
        out.push_str(&")".repeat(open.len()));
        out
    }

    #[test]
    fn decodes_named_numeric_and_legacy_references() {
        assert_eq!(
            decoded("caf&eacute; &amp; &#233;&#x41;&#150;", false),
            "café & éA–"
        );
        assert_eq!(
            decoded("&copy 2019 &notit; &unknown;", false),
            "© 2019 ¬it; &unknown;"
        );
        assert_eq!(decoded("?a=1&copy=2&amp;b", true), "?a=1&copy=2&b");
    }

    #[test]
    fn closes_implied_elements_like_a_browser() {
        assert_eq!(
            outline("<p>one<p>two<div>three</div>"),
            "p(one)p(two)div(three)"
        );
        assert_eq!(outline("<ul><li>a<li>b</ul>c"), "ul(li(a)li(b))c");
        assert_eq!(
            outline("<table><tr><td>a<td>b<tr><td>c</table>"),
            "table(tr(td(a)td(b))tr(td(c)))"
        );
        assert_eq!(outline("<div><span>a</div>b"), "div(span(a))b");
        assert_eq!(outline("<span><div>a</span>b</div>"), "span(div(ab))");
        assert_eq!(outline("<a href=x>1<a href=y>2"), "a(1)a(2)");
        assert_eq!(outline("<p><em>a</em>b<x-y>c</x-y>d"), "p(em(a)bother(c)d)");
    }

    #[test]
    fn skips_scripts_styles_comments_and_svg() {
        let html = "<script>if (a</b) {}</script><style>p{}</style><!-- <p>no</p> -->\
            <svg><svg></svg><text>chart</text></svg><p title='a>b'>yes</p>";
        assert_eq!(outline(html), "p(yes)");
    }

    #[test]
    fn reads_title_base_and_image_sources() {
        let document = parse(
            "<title>A &amp; B</title><base href='/x/'><img src='data:,' data-src='a.png' alt='A'>\
             <img srcset=' b.png 1x, c.png 2x'>",
            false,
        )
        .unwrap();
        assert_eq!(document.str(document.title), "A & B");
        assert_eq!(document.str(document.base), "/x/");
        let sources: Vec<&str> = document
            .nodes
            .iter()
            .filter(|node| node.tag == Tag::Img)
            .map(|node| document.str(node.value))
            .collect();
        assert_eq!(sources, ["a.png", "c.png"]);
    }
}
