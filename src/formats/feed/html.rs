//! Turns the HTML fragments in feed items into Markdown blocks without building a DOM.
//! Only links, emphasis, code, headings, lists and image descriptions survive;
//! everything else, including scripts and styles, is dropped.

use std::borrow::Cow;

use crate::model::{Block, ListItem};

const MAX_LIST_DEPTH: usize = 8;
const MAX_INLINE_DEPTH: usize = 16;

/// Converts an HTML fragment to blocks. Headings move down by `heading_offset` levels.
pub(super) fn blocks(html: &str, heading_offset: u8) -> Vec<Block> {
    let mut converter = Converter::new(heading_offset);
    let mut tokens = Tokens::new(html);
    while let Some(token) = tokens.next() {
        match token {
            Token::Text(text) => converter.text(&decode_entities(text)),
            Token::Start(tag) => converter.start(&tag),
            Token::End(name) => converter.end(&name),
        }
    }
    converter.finish()
}

/// Converts an HTML fragment to one line of text.
pub(super) fn plain(html: &str) -> String {
    let mut text = String::new();
    let mut space = false;
    let mut tokens = Tokens::new(html);
    while let Some(token) = tokens.next() {
        match token {
            Token::Text(raw) => {
                let raw = decode_entities(raw);
                space |= raw.starts_with(char::is_whitespace);
                let mut words = raw.split_whitespace();
                if let Some(first) = words.next() {
                    if space && !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(first);
                    for word in words {
                        text.push(' ');
                        text.push_str(word);
                    }
                    space = raw.ends_with(char::is_whitespace);
                }
            }
            Token::Start(Tag { name, .. }) | Token::End(name) => {
                space |= is_block(&name) || matches!(name.as_ref(), "br" | "td" | "th");
            }
        }
    }
    text
}

/// A URL that is safe to put in a Markdown link, or none for schemes that run code.
pub(super) fn safe_url(url: &str) -> Option<String> {
    let url = url.trim();
    let compact: String = url
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    let scheme_end = compact.find([':', '/', '?', '#']);
    if let Some(end) = scheme_end
        && compact.as_bytes()[end] == b':'
    {
        let scheme = &compact[..end];
        if !["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
        {
            return None;
        }
    }
    let mut safe = String::with_capacity(url.len());
    for character in url.chars().filter(|c| !c.is_control()) {
        match character {
            ' ' => safe.push_str("%20"),
            '(' => safe.push_str("%28"),
            ')' => safe.push_str("%29"),
            '<' => safe.push_str("%3C"),
            '>' => safe.push_str("%3E"),
            _ => safe.push(character),
        }
    }
    (!safe.is_empty()).then_some(safe)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Style {
    Link,
    Strong,
    Emphasis,
    Code,
}

struct Open {
    style: Style,
    start: usize,
    href: Option<String>,
}

struct List {
    ordered: bool,
}

struct Converter {
    heading_offset: u8,
    blocks: Vec<Block>,
    text: String,
    pending_space: bool,
    open: Vec<Open>,
    lists: Vec<List>,
    items: Vec<ListItem>,
    in_item: bool,
    heading: Option<u8>,
    preformatted: bool,
}

impl Converter {
    fn new(heading_offset: u8) -> Self {
        Self {
            heading_offset,
            blocks: Vec::new(),
            text: String::new(),
            pending_space: false,
            open: Vec::new(),
            lists: Vec::new(),
            items: Vec::new(),
            in_item: false,
            heading: None,
            preformatted: false,
        }
    }

    fn text(&mut self, text: &str) {
        if self.preformatted {
            self.text.push_str(text);
        } else {
            self.pending_space |= text.starts_with(char::is_whitespace);
            let mut words = text.split_whitespace();
            if let Some(first) = words.next() {
                self.word_break();
                self.text.push_str(first);
                for word in words {
                    self.text.push(' ');
                    self.text.push_str(word);
                }
                self.pending_space = text.ends_with(char::is_whitespace);
            }
        }
    }

    fn word_break(&mut self) {
        if self.pending_space && !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push(' ');
        }
        self.pending_space = false;
    }

    fn line_break(&mut self) {
        let trimmed = self.text.trim_end_matches(' ').len();
        self.text.truncate(trimmed);
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push('\n');
        }
        self.pending_space = false;
    }

    fn start(&mut self, tag: &Tag<'_>) {
        let name = tag.name.as_ref();
        match name {
            "br" if self.preformatted => self.text.push('\n'),
            "br" => self.line_break(),
            "td" | "th" => self.pending_space = true,
            "a" => {
                let href = tag.attribute("href").and_then(|href| safe_url(&href));
                self.open_style(Style::Link, href);
            }
            "strong" | "b" => self.open_style(Style::Strong, None),
            "em" | "i" => self.open_style(Style::Emphasis, None),
            "code" if !self.preformatted => self.open_style(Style::Code, None),
            "img" => {
                if let Some(alt) = tag.attribute("alt") {
                    let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !alt.is_empty() && self.lists.is_empty() {
                        self.flush_paragraphs();
                        self.blocks.push(Block::Image { alt });
                    } else if !alt.is_empty() {
                        self.text(&alt);
                    }
                }
            }
            "ul" | "ol" => {
                self.close_item();
                if self.lists.is_empty() {
                    self.flush_paragraphs();
                }
                if self.lists.len() < MAX_LIST_DEPTH {
                    self.lists.push(List {
                        ordered: name == "ol",
                    });
                }
            }
            "li" => {
                if self.lists.is_empty() {
                    self.flush_paragraphs();
                    self.lists.push(List { ordered: false });
                }
                self.close_item();
                self.text.clear();
                self.pending_space = false;
                self.in_item = true;
            }
            "pre" => {
                self.block_break();
                self.preformatted = true;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if self.lists.is_empty() => {
                self.block_break();
                self.heading = name.as_bytes()[1].checked_sub(b'0');
            }
            _ if is_block(name) => self.block_break(),
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        match name {
            "a" => self.close_style(Style::Link),
            "strong" | "b" => self.close_style(Style::Strong),
            "em" | "i" => self.close_style(Style::Emphasis),
            "code" => self.close_style(Style::Code),
            "ul" | "ol" => {
                self.close_item();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.flush_list();
                }
            }
            "li" => self.close_item(),
            "pre" if !self.lists.is_empty() => {
                self.preformatted = false;
                self.line_break();
            }
            "pre" => {
                self.preformatted = false;
                let code = self.text.trim_matches('\n').to_owned();
                self.text.clear();
                self.open.clear();
                if !code.is_empty() {
                    self.blocks
                        .push(Block::Paragraph(format!("```\n{code}\n```")));
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if self.heading.is_some() => self.block_break(),
            _ if is_block(name) => self.block_break(),
            _ => {}
        }
    }

    fn open_style(&mut self, style: Style, href: Option<String>) {
        if self.open.len() < MAX_INLINE_DEPTH {
            self.open.push(Open {
                style,
                start: self.text.len(),
                href,
            });
        }
    }

    fn close_style(&mut self, style: Style) {
        let Some(index) = self.open.iter().rposition(|open| open.style == style) else {
            return;
        };
        let open = self.open.remove(index);
        self.open.truncate(index);
        let Some(inner) = self.text.get(open.start..) else {
            return;
        };
        let (before, after) = match (style, &open.href) {
            (Style::Link, None) => return,
            (Style::Link, Some(_)) => ("[", "]"),
            (Style::Strong, _) => ("**", "**"),
            (Style::Emphasis, _) => ("*", "*"),
            (Style::Code, _) => ("`", "`"),
        };
        let content = inner.trim();
        if content.is_empty() {
            return;
        }
        let mut wrapped = String::with_capacity(inner.len() + 16);
        wrapped.push_str(&inner[..inner.len() - inner.trim_start().len()]);
        wrapped.push_str(before);
        if style == Style::Link {
            wrapped.push_str(&content.replace(['[', ']'], ""));
        } else {
            wrapped.push_str(content);
        }
        wrapped.push_str(after);
        if let Some(href) = &open.href {
            wrapped.push('(');
            wrapped.push_str(href);
            wrapped.push(')');
        }
        wrapped.push_str(&inner[inner.trim_end().len()..]);
        self.text.truncate(open.start);
        self.text.push_str(&wrapped);
    }

    fn block_break(&mut self) {
        if self.lists.is_empty() {
            self.flush_paragraphs();
        } else {
            self.line_break();
        }
    }

    fn close_item(&mut self) {
        if !self.in_item {
            return;
        }
        self.in_item = false;
        self.open.clear();
        let text = std::mem::take(&mut self.text);
        let text = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        self.pending_space = false;
        if !text.is_empty() {
            self.items.push(ListItem {
                depth: u8::try_from(self.lists.len().saturating_sub(1)).unwrap_or(u8::MAX),
                ordered: self.lists.last().is_some_and(|list| list.ordered),
                label: None,
                text,
            });
        }
    }

    fn flush_list(&mut self) {
        if !self.items.is_empty() {
            self.blocks
                .push(Block::List(std::mem::take(&mut self.items)));
        }
    }

    fn flush_paragraphs(&mut self) {
        self.open.clear();
        self.pending_space = false;
        let text = std::mem::take(&mut self.text);
        if let Some(level) = self.heading.take() {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                self.blocks.push(Block::Heading {
                    level: level.saturating_add(self.heading_offset).clamp(1, 6),
                    text,
                });
            }
            return;
        }
        for paragraph in text.split("\n\n") {
            let paragraph = paragraph
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if !paragraph.is_empty() {
                self.blocks.push(Block::Paragraph(paragraph));
            }
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.close_item();
        self.lists.clear();
        self.flush_list();
        self.preformatted = false;
        self.flush_paragraphs();
        self.blocks
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "aside"
            | "nav"
            | "blockquote"
            | "figure"
            | "figcaption"
            | "table"
            | "tr"
            | "thead"
            | "tbody"
            | "tfoot"
            | "dl"
            | "dt"
            | "dd"
            | "form"
            | "fieldset"
            | "details"
            | "summary"
            | "hr"
            | "address"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}

struct Tag<'a> {
    name: Cow<'a, str>,
    attributes: &'a str,
}

impl Tag<'_> {
    fn attribute(&self, wanted: &str) -> Option<String> {
        attribute(self.attributes, wanted)
    }
}

/// The decoded value of an attribute in the text after a tag's name.
pub(super) fn attribute(attributes: &str, wanted: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            rest = if let Some(quote @ ('"' | '\'')) = after.chars().next() {
                let inner = &after[1..];
                let end = inner.find(quote).unwrap_or(inner.len());
                value = &inner[..end];
                inner.get(end + 1..).unwrap_or("")
            } else {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                value = &after[..end];
                &after[end..]
            };
        }
        if name.eq_ignore_ascii_case(wanted) {
            return Some(decode_entities(value).into_owned());
        }
    }
}

enum Token<'a> {
    Text(&'a str),
    Start(Tag<'a>),
    End(Cow<'a, str>),
}

struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn new(html: &'a str) -> Self {
        Self { rest: html }
    }

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            let Some(lt) = self.rest.find('<') else {
                return Some(Token::Text(std::mem::take(&mut self.rest)));
            };
            if lt > 0 {
                let (text, rest) = self.rest.split_at(lt);
                self.rest = rest;
                return Some(Token::Text(text));
            }
            let after = &self.rest[1..];
            if let Some(comment) = after.strip_prefix("!--") {
                self.rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            let first = after.bytes().next();
            if matches!(first, Some(b'!' | b'?')) {
                self.rest = after.find('>').map_or("", |end| &after[end + 1..]);
                continue;
            }
            let closing = first == Some(b'/');
            let name_start = usize::from(closing);
            if !after
                .as_bytes()
                .get(name_start)
                .is_some_and(u8::is_ascii_alphabetic)
            {
                self.rest = after;
                return Some(Token::Text("<"));
            }
            let end = tag_end(after);
            let inside = &after[name_start..end];
            self.rest = after.get(end + 1..).unwrap_or("");
            let name_len = inside
                .find(|c: char| c.is_whitespace() || c == '/')
                .unwrap_or(inside.len());
            let name = inside[..name_len].to_ascii_lowercase();
            if closing {
                return Some(Token::End(Cow::Owned(name)));
            }
            if matches!(name.as_str(), "script" | "style") {
                self.skip_raw_text(&name);
            }
            return Some(Token::Start(Tag {
                name: Cow::Owned(name),
                attributes: &inside[name_len..],
            }));
        }
    }

    fn skip_raw_text(&mut self, name: &str) {
        let bytes = self.rest.as_bytes();
        let close = format!("</{name}");
        let found = (0..bytes.len()).find(|&index| {
            bytes[index] == b'<'
                && bytes
                    .get(index..index + close.len())
                    .is_some_and(|candidate| candidate.eq_ignore_ascii_case(close.as_bytes()))
        });
        self.rest = match found {
            Some(index) => &self.rest[index..],
            None => "",
        };
    }
}

/// The index of the `>` that ends the tag, skipping quoted attribute values.
fn tag_end(tag: &str) -> usize {
    let mut quote = None;
    for (index, byte) in tag.bytes().enumerate() {
        match (quote, byte) {
            (None, b'>') => return index,
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            _ => {}
        }
    }
    tag.len()
}

const ENTITIES: [(&str, &str); 28] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", " "),
    ("ndash", "–"),
    ("mdash", "—"),
    ("hellip", "…"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("bull", "•"),
    ("middot", "·"),
    ("euro", "€"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("deg", "°"),
    ("times", "×"),
    ("eacute", "é"),
    ("shy", ""),
];

pub(super) fn decode_entities(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        decoded.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let reference = rest[1..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '#')
            .filter(|&end| end > 0 && end <= 10 && rest.as_bytes()[1 + end] == b';');
        let Some(end) = reference else {
            decoded.push('&');
            rest = &rest[1..];
            continue;
        };
        let body = &rest[1..=end];
        let replacement = if let Some(number) = body.strip_prefix('#') {
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            };
            code.and_then(char::from_u32)
                .filter(|c| !c.is_control() || c.is_whitespace())
                .map(|c| Cow::Owned(c.to_string()))
        } else {
            ENTITIES
                .iter()
                .find(|(name, _)| *name == body)
                .map(|(_, text)| Cow::Borrowed(*text))
        };
        if let Some(text) = replacement {
            decoded.push_str(&text);
            rest = &rest[end + 2..];
        } else {
            decoded.push('&');
            rest = &rest[1..];
        }
    }
    decoded.push_str(rest);
    Cow::Owned(decoded)
}

#[cfg(test)]
mod tests {
    use super::{blocks, decode_entities, plain, safe_url};
    use crate::render;

    fn markdown(html: &str) -> String {
        render::markdown(&blocks(html, 0))
    }

    #[test]
    fn converts_inline_markup_and_paragraphs() {
        assert_eq!(
            markdown(
                "<p>A <b>bold</b>, <em> loose </em> and <code>code</code>.</p><p>Two<br>lines<br><br>New</p>"
            ),
            "A **bold**, *loose* and `code`.\n\nTwo\nlines\n\nNew"
        );
    }

    #[test]
    fn converts_nested_lists_and_headings() {
        assert_eq!(
            markdown(
                "<h1>Top</h1><ul><li>a<ul><li>b</li></ul></li><li>c</li></ul><ol><li>x</li></ol>"
            ),
            "# Top\n\n- a\n  - b\n- c\n\n1. x"
        );
        assert_eq!(
            render::markdown(&blocks("<h1>Top</h1><h4>Deep</h4>", 3)),
            "#### Top\n\n###### Deep"
        );
    }

    #[test]
    fn keeps_preformatted_text_verbatim() {
        assert_eq!(
            markdown("<p>Run:</p><pre><code>a  b\n  c</code></pre>"),
            "Run:\n\n```\na  b\n  c\n```"
        );
    }

    #[test]
    fn drops_scripts_styles_comments_and_unknown_tags() {
        assert_eq!(
            markdown(
                "<!-- hi --><script>if (a<b) { x = \"<div\" }</script><style>p{}</style><span class=x>kept</span> text<unknown/>"
            ),
            "kept text"
        );
        assert_eq!(markdown("<p>unclosed <script>alert(1)"), "unclosed");
    }

    #[test]
    fn treats_stray_angle_brackets_as_text() {
        assert_eq!(markdown("1 < 2 and 3 > 2, a<b"), "1 < 2 and 3 > 2, a");
        assert_eq!(plain("5 < 6 &amp; 7"), "5 < 6 & 7");
    }

    #[test]
    fn plain_text_collapses_whitespace_across_blocks() {
        assert_eq!(
            plain("<p>One\n two</p><p>Three</p><table><tr><td>a</td><td>b</td></tr></table>"),
            "One two Three a b"
        );
    }

    #[test]
    fn decodes_entities_but_leaves_unknown_ones() {
        assert_eq!(
            decode_entities("&amp; &lt; &#8217; &#x2014; &nbsp;|&bogus; &#0; AT&T &"),
            "& < ’ —  |&bogus; &#0; AT&T &"
        );
    }

    #[test]
    fn links_survive_only_for_safe_schemes() {
        assert_eq!(
            safe_url("https://a.test/x(1)"),
            Some("https://a.test/x%281%29".into())
        );
        assert_eq!(safe_url(" /a b "), Some("/a%20b".into()));
        assert_eq!(safe_url("mailto:a@b.test"), Some("mailto:a@b.test".into()));
        assert_eq!(safe_url("#top"), Some("#top".into()));
        assert_eq!(safe_url("javascript:alert(1)"), None);
        assert_eq!(safe_url("java\tscript:alert(1)"), None);
        assert_eq!(safe_url("data:text/html,x"), None);
        assert_eq!(safe_url(""), None);
        assert_eq!(
            markdown(r#"<a href="x[1]">a [b]</a> <a>no href</a>"#),
            "[a b](x[1]) no href"
        );
    }

    #[test]
    fn nesting_beyond_the_limits_does_not_misbehave() {
        let deep = "<ul><li>x".repeat(50) + &"</li></ul>".repeat(50);
        assert!(markdown(&deep).starts_with("- x"));
        let inline = "<b>".repeat(100) + "x" + &"</b>".repeat(100);
        assert!(markdown(&inline).contains('x'));
    }
}
