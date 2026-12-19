use quick_xml::escape::{escape, resolve_predefined_entity};
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::super::html;
use crate::{ParseError, Stop};

/// Items a feed, or addresses a sitemap, may list. The sitemap protocol allows 50,000.
const MAX_ENTRIES: usize = 50_000;

pub(super) enum FeedFile {
    Feed(Feed),
    Sitemap(Sitemap),
}

#[derive(Default)]
pub(super) struct Feed {
    pub title: String,
    pub link: String,
    pub description: String,
    pub items: Vec<Item>,
    /// Whether the feed lists more than [`MAX_ENTRIES`] items.
    pub truncated: bool,
}

#[derive(Default)]
pub(super) struct Item {
    pub title: String,
    pub link: String,
    /// When the item was published, or else last updated.
    pub date: String,
    /// When an Atom entry was last updated.
    pub updated: String,
    pub author: String,
    pub body: Body,
}

/// Item text as the feed wrote it. HTML text still needs converting.
#[derive(Default)]
pub(super) struct Body {
    pub markup: String,
    pub html: bool,
}

pub(super) struct Sitemap {
    pub index: bool,
    pub locations: Vec<Location>,
    /// Whether the sitemap lists more than [`MAX_ENTRIES`] addresses.
    pub truncated: bool,
}

/// A `<url>` of a sitemap, or a `<sitemap>` of a sitemap index.
#[derive(Default)]
pub(super) struct Location {
    pub loc: String,
    pub lastmod: String,
    pub changefreq: String,
    pub priority: String,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Kind {
    Rss,
    Atom,
    Rdf,
    Urlset,
    SitemapIndex,
}

/// Reads up to the root element and says what kind of document it opens.
pub(super) fn open(reader: &mut Reader<&[u8]>) -> Option<Kind> {
    loop {
        match reader.read_event().ok()? {
            Event::Start(root) | Event::Empty(root) => {
                return match root.local_name().into_inner() {
                    "rss" => Some(Kind::Rss),
                    "feed" => Some(Kind::Atom),
                    "RDF" if root.attributes_raw().contains("purl.org/rss/1.0") => Some(Kind::Rdf),
                    "urlset" => Some(Kind::Urlset),
                    "sitemapindex" => Some(Kind::SitemapIndex),
                    _ => None,
                };
            }
            Event::Text(text) if !text.xml10_content().trim().is_empty() => return None,
            Event::Text(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::DocType(_) => {}
            _ => return None,
        }
    }
}

/// Parses a feed or sitemap. A document that breaks after its root element keeps
/// whatever was read before the break.
pub(super) fn parse(text: &str, stop: Option<&Stop>) -> Result<FeedFile, ParseError> {
    let mut reader = Reader::from_str(text);
    let kind = open(&mut reader).ok_or(ParseError::InvalidFeed)?;
    Ok(match kind {
        Kind::Rss => FeedFile::Feed(feed(&mut reader, "rss", false, stop)?),
        Kind::Rdf => FeedFile::Feed(feed(&mut reader, "RDF", false, stop)?),
        Kind::Atom => FeedFile::Feed(feed(&mut reader, "feed", true, stop)?),
        Kind::Urlset => FeedFile::Sitemap(sitemap(&mut reader, false, stop)?),
        Kind::SitemapIndex => FeedFile::Sitemap(sitemap(&mut reader, true, stop)?),
    })
}

/// Element names without prefixes, except for the few prefixed names that carry
/// feed fields. Other prefixed names, such as media extensions, never match.
fn key(qualified: &str) -> &str {
    match qualified {
        "dc:creator" => "creator",
        "dc:date" => "date",
        "content:encoded" => "encoded",
        other if other.contains(':') => "",
        other => other,
    }
}

#[derive(Clone, Copy)]
enum Role {
    Title,
    Link,
    Date,
    Updated,
    Author,
    Summary,
    Content,
}

fn role(name: &str, parent: &str) -> Option<Role> {
    let item = matches!(parent, "item" | "entry");
    let owner = item || matches!(parent, "channel" | "feed");
    match name {
        "title" if owner => Some(Role::Title),
        "link" if owner => Some(Role::Link),
        "pubDate" | "published" | "date" if item => Some(Role::Date),
        "updated" if item => Some(Role::Updated),
        "creator" if item => Some(Role::Author),
        "name" if parent == "author" => Some(Role::Author),
        "description" | "summary" | "subtitle" if owner => Some(Role::Summary),
        "content" | "encoded" if item => Some(Role::Content),
        _ => None,
    }
}

#[derive(Default)]
struct Draft {
    item: Item,
    updated: String,
    summary: Body,
    content: Body,
}

impl Draft {
    fn finish(self) -> Item {
        let Self {
            mut item,
            updated,
            summary,
            content,
        } = self;
        if item.date.is_empty() {
            item.date.clone_from(&updated);
        }
        item.updated = updated;
        item.body = if content.markup.trim().is_empty() {
            summary
        } else {
            content
        };
        item
    }
}

fn first(slot: &mut String, value: String) {
    if slot.is_empty() {
        *slot = value;
    }
}

fn feed(
    reader: &mut Reader<&[u8]>,
    root: &str,
    atom: bool,
    stop: Option<&Stop>,
) -> Result<Feed, ParseError> {
    let mut feed = Feed::default();
    let mut draft: Option<Draft> = None;
    let mut stack = vec![root.to_owned()];
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(start) => {
                let name = key(start.name().into_inner());
                let parent = stack.last().map_or("", String::as_str);
                if draft.is_none()
                    && matches!(name, "item" | "entry")
                    && matches!(parent, "channel" | "RDF" | "feed")
                {
                    draft = Some(Draft::default());
                } else if let Some(role) = role(name, parent) {
                    let href = matches!(role, Role::Link)
                        .then(|| attribute(&start, "href"))
                        .flatten();
                    if let Some(href) = href {
                        alternate_link(&mut feed, &mut draft, &start, href);
                    } else {
                        let html = !atom
                            || attribute(&start, "type")
                                .is_some_and(|kind| kind.contains("html") || kind.contains("xml"));
                        let markup = inner(reader);
                        assign(&mut feed, &mut draft, role, markup, html)?;
                        continue;
                    }
                }
                stack.push(name.to_owned());
            }
            Event::Empty(start) => {
                if key(start.name().into_inner()) == "link"
                    && stack
                        .last()
                        .is_some_and(|parent| role("link", parent).is_some())
                    && let Some(href) = attribute(&start, "href")
                {
                    alternate_link(&mut feed, &mut draft, &start, href);
                }
            }
            Event::Text(text) => author_text(&stack, &mut draft, &text.xml10_content()),
            Event::CData(text) => author_text(&stack, &mut draft, &text.xml10_content()),
            Event::End(_) => {
                let closed = stack.pop().unwrap_or_default();
                if matches!(closed.as_str(), "item" | "entry")
                    && matches!(
                        stack.last().map(String::as_str),
                        Some("channel" | "RDF" | "feed")
                    )
                    && let Some(done) = draft.take()
                {
                    crate::stop::check(stop)?;
                    if feed.items.len() == MAX_ENTRIES {
                        feed.truncated = true;
                        break;
                    }
                    feed.items.push(done.finish());
                }
                if stack.is_empty() {
                    break;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(feed)
}

fn attribute(start: &BytesStart<'_>, name: &str) -> Option<String> {
    let value = start.try_get_attribute(name).ok()??;
    Some(
        value
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .ok()?
            .into_owned(),
    )
}

fn alternate_link(
    feed: &mut Feed,
    draft: &mut Option<Draft>,
    start: &BytesStart<'_>,
    href: String,
) {
    let alternate = attribute(start, "rel").is_none_or(|rel| rel == "alternate");
    if alternate {
        let slot = draft
            .as_mut()
            .map_or(&mut feed.link, |draft| &mut draft.item.link);
        first(slot, href);
    }
}

fn author_text(stack: &[String], draft: &mut Option<Draft>, text: &str) {
    if stack.last().is_some_and(|parent| parent == "author")
        && let Some(draft) = draft
    {
        first(&mut draft.item.author, collapse(text));
    }
}

fn assign(
    feed: &mut Feed,
    draft: &mut Option<Draft>,
    role: Role,
    markup: String,
    html: bool,
) -> Result<(), ParseError> {
    let text = |markup: &str| {
        if html {
            html::plain(markup)
        } else {
            Ok(collapse(markup))
        }
    };
    match (draft.as_mut(), role) {
        (Some(draft), Role::Title) => first(&mut draft.item.title, text(&markup)?),
        (Some(draft), Role::Link) => first(&mut draft.item.link, collapse(&markup)),
        (Some(draft), Role::Date) => first(&mut draft.item.date, collapse(&markup)),
        (Some(draft), Role::Updated) => first(&mut draft.updated, collapse(&markup)),
        (Some(draft), Role::Author) => first(&mut draft.item.author, text(&markup)?),
        (Some(draft), Role::Summary) if draft.summary.markup.is_empty() => {
            draft.summary = Body { markup, html };
        }
        (Some(draft), Role::Content) if draft.content.markup.is_empty() => {
            draft.content = Body { markup, html };
        }
        (None, Role::Title) => first(&mut feed.title, text(&markup)?),
        (None, Role::Link) => first(&mut feed.link, collapse(&markup)),
        (None, Role::Summary) => first(&mut feed.description, text(&markup)?),
        _ => {}
    }
    Ok(())
}

fn sitemap(
    reader: &mut Reader<&[u8]>,
    index: bool,
    stop: Option<&Stop>,
) -> Result<Sitemap, ParseError> {
    let mut sitemap = Sitemap {
        index,
        locations: Vec::new(),
        truncated: false,
    };
    let mut entry: Option<Location> = None;
    let mut depth = 1;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(start) => {
                let name = key(start.name().into_inner());
                if depth == 1 && matches!(name, "url" | "sitemap") {
                    entry = Some(Location::default());
                } else if let (2, Some(entry)) = (depth, entry.as_mut()) {
                    let slot = match name {
                        "loc" => Some(&mut entry.loc),
                        "lastmod" => Some(&mut entry.lastmod),
                        "changefreq" => Some(&mut entry.changefreq),
                        "priority" => Some(&mut entry.priority),
                        _ => None,
                    };
                    if let Some(slot) = slot {
                        first(slot, collapse(&inner(reader)));
                        continue;
                    }
                }
                depth += 1;
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 1
                    && let Some(done) = entry.take()
                    && !done.loc.is_empty()
                {
                    if sitemap.locations.len().is_multiple_of(1024) {
                        crate::stop::check(stop)?;
                    }
                    if sitemap.locations.len() == MAX_ENTRIES {
                        sitemap.truncated = true;
                        break;
                    }
                    sitemap.locations.push(done);
                }
                if depth == 0 {
                    break;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(sitemap)
}

/// The content of the element whose start tag was just read, through its end tag.
/// Text becomes HTML source: escaped text and CDATA are taken as written, and nested
/// XML elements, as in XHTML content, are written back out as tags.
fn inner(reader: &mut Reader<&[u8]>) -> String {
    let mut output = String::new();
    let mut depth = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                depth += 1;
                output.push('<');
                output.push_str(&start);
                output.push('>');
            }
            Ok(Event::Empty(start)) => {
                output.push('<');
                output.push_str(&start);
                output.push_str("/>");
            }
            Ok(Event::End(end)) => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                output.push_str("</");
                output.push_str(end.name().as_ref());
                output.push('>');
            }
            Ok(Event::Text(text)) => push_text(&mut output, &text.xml10_content(), depth),
            Ok(Event::CData(text)) => push_text(&mut output, &text.xml10_content(), depth),
            Ok(Event::GeneralRef(reference)) => {
                let text = match reference.resolve_char_ref() {
                    Ok(Some(character)) => character.to_string(),
                    _ => resolve_predefined_entity(&reference)
                        .unwrap_or("")
                        .to_owned(),
                };
                push_text(&mut output, &text, depth);
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
    }
    output
}

fn push_text(output: &mut String, text: &str, depth: usize) {
    if depth == 0 {
        output.push_str(text);
    } else {
        output.push_str(&escape(text));
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
