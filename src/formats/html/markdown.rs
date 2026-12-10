use super::parse::{DROPPED, Document, HIDDEN, PRESENTATION, SPACE};
use super::references::{is_addressable, is_followable};
use super::tag::Tag;
use super::url;
use crate::Images;
use crate::model::{Block, ListItem};

/// Converts the subtrees at `roots` to blocks, skipping nodes marked in `removed`.
/// What to do with headings that introduce nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Headings {
    /// Page furniture: drop them.
    DropEmpty,
    /// Authored fragments, such as feed items: keep every heading.
    Keep,
}

pub(super) fn blocks(
    document: &Document,
    roots: &[u32],
    removed: &[bool],
    base: Option<&str>,
    headings: Headings,
    images: Images,
) -> Vec<Block> {
    let mut renderer = Renderer {
        document,
        removed,
        base,
        images,
        blocks: Vec::new(),
        inline: Inline::default(),
    };
    for &root in roots {
        if root == 0 {
            renderer.children(0);
        } else {
            renderer.node(root);
        }
    }
    renderer.flush();
    if headings == Headings::DropEmpty {
        drop_empty_sections(&mut renderer.blocks);
    }
    renderer.blocks
}

struct Renderer<'a> {
    document: &'a Document,
    removed: &'a [bool],
    base: Option<&'a str>,
    images: Images,
    blocks: Vec<Block>,
    inline: Inline,
}

impl<'a> Renderer<'a> {
    fn nested(&self) -> Self {
        Renderer {
            document: self.document,
            removed: self.removed,
            base: self.base,
            images: self.images,
            blocks: Vec::new(),
            inline: Inline::default(),
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.flush();
        drop_empty_sections(&mut self.blocks);
        self.blocks
    }

    fn flush(&mut self) {
        let text = self.inline.take();
        if !text.is_empty() {
            self.blocks.push(Block::Paragraph(text));
        }
    }

    fn children(&mut self, index: u32) {
        let end = self.document.nodes[index as usize].end;
        let mut child = index + 1;
        while child < end {
            self.node(child);
            child = self.document.nodes[child as usize].end;
        }
    }

    fn skipped(&self, index: u32) -> bool {
        self.removed[index as usize]
            || self.document.nodes[index as usize].flags & (HIDDEN | DROPPED) != 0
    }

    fn node(&mut self, index: u32) {
        if self.skipped(index) {
            return;
        }
        let node = self.document.nodes[index as usize];
        match node.tag {
            Tag::Text => {
                if node.flags & SPACE != 0 {
                    self.inline.space(Gap::Space);
                } else {
                    self.inline.text(self.document.str(node.value));
                }
            }
            Tag::Br => self.inline.space(Gap::Line),
            Tag::Img => self.image(index),
            Tag::A => {
                let href = self.document.str(node.value).trim();
                let mark = if is_followable(href) {
                    Mark::Link(url::resolve(self.base, href))
                } else {
                    Mark::Plain
                };
                self.marked(index, mark);
            }
            Tag::B | Tag::Strong => self.marked(index, Mark::Bold),
            Tag::I | Tag::Em => self.marked(index, Mark::Italic),
            Tag::S | Tag::Del => self.marked(index, Mark::Strike),
            Tag::Code | Tag::Kbd | Tag::Samp | Tag::Tt => {
                let mut code = String::new();
                self.raw_text(index, &mut code);
                self.inline.code(&code);
            }
            tag if tag.is_heading() => {
                self.flush();
                self.children(index);
                let text = self.inline.take().replace('\n', " ");
                if !text.is_empty() {
                    self.blocks.push(Block::Heading {
                        level: tag.heading_level(),
                        text,
                    });
                }
            }
            Tag::Ul | Tag::Ol | Tag::Menu => {
                self.flush();
                let mut items = Vec::new();
                self.list(index, 0, &mut items);
                if !items.is_empty() {
                    self.blocks.push(Block::List(items));
                }
            }
            Tag::Table if self.is_data_table(index) => {
                self.flush();
                let rows = self.table(index);
                if !rows.is_empty() {
                    self.blocks.push(Block::Table(rows));
                }
            }
            Tag::Pre => {
                self.flush();
                let mut text = String::new();
                self.raw_text(index, &mut text);
                let text = text.strip_prefix('\n').unwrap_or(&text).trim_end();
                if !text.trim().is_empty() {
                    let label = self.code_language(index);
                    self.blocks.push(Block::Code {
                        language: (!label.is_empty()).then(|| label.to_owned()),
                        text: text.to_owned(),
                    });
                }
            }
            Tag::Blockquote => {
                self.flush();
                let mut inner = self.nested();
                inner.children(index);
                let blocks = inner.finish();
                if !blocks.is_empty() {
                    self.blocks.push(Block::Quote(blocks));
                }
            }
            tag if tag.is_block() => {
                self.flush();
                self.children(index);
                self.flush();
            }
            _ => self.children(index),
        }
    }

    fn marked(&mut self, index: u32, mark: Mark) {
        self.inline.enter(mark);
        self.children(index);
        self.inline.exit();
    }

    fn image(&mut self, index: u32) {
        let node = self.document.nodes[index as usize];
        let source = self.document.str(node.value).trim();
        let shown = match self.images {
            Images::Omit => false,
            Images::Inline if is_inline_image(source) => true,
            Images::Link | Images::Inline => is_addressable(source),
        };
        if !shown {
            return;
        }
        let alt = self
            .document
            .str(node.label)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut markdown = String::from("![");
        for ch in alt.chars() {
            if matches!(ch, '[' | ']' | '\\') {
                markdown.push('\\');
            }
            markdown.push(ch);
        }
        markdown.push_str("](");
        markdown.push_str(&destination(&url::resolve(self.base, source)));
        markdown.push(')');
        self.inline.raw(&markdown);
    }

    fn code_language(&self, index: u32) -> &str {
        let node = self.document.nodes[index as usize];
        if !node.label.is_empty() {
            return self.document.str(node.label);
        }
        self.document.nodes[index as usize + 1..node.end as usize]
            .iter()
            .find(|child| child.tag == Tag::Code && !child.label.is_empty())
            .map_or("", |child| self.document.str(child.label))
    }

    fn raw_text(&self, index: u32, out: &mut String) {
        let end = self.document.nodes[index as usize].end;
        let mut child = index + 1;
        while child < end {
            let node = self.document.nodes[child as usize];
            if self.skipped(child) {
                child = node.end;
                continue;
            }
            match node.tag {
                Tag::Text if node.flags & SPACE != 0 => out.push(' '),
                Tag::Text => out.push_str(self.document.str(node.value)),
                Tag::Br => out.push('\n'),
                tag if tag.is_block() && !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
                _ => {}
            }
            child += 1;
        }
    }

    fn list(&mut self, index: u32, depth: u8, items: &mut Vec<ListItem>) {
        let ordered = self.document.nodes[index as usize].tag == Tag::Ol;
        let end = self.document.nodes[index as usize].end;
        let mut child = index + 1;
        while child < end {
            let node = self.document.nodes[child as usize];
            let next = node.end;
            if self.skipped(child) {
                child = next;
                continue;
            }
            if matches!(node.tag, Tag::Ul | Tag::Ol) {
                self.list(child, depth.saturating_add(1), items);
                child = next;
                continue;
            }
            let mut inner = self.nested();
            if node.tag == Tag::Li {
                inner.children(child);
            } else {
                inner.node(child);
            }
            let blocks = inner.finish();
            let mut text = String::new();
            let mut nested = Vec::new();
            for block in blocks {
                match block {
                    Block::List(list) => nested.extend(list.into_iter().map(|item| ListItem {
                        depth: item.depth.saturating_add(depth).saturating_add(1),
                        ..item
                    })),
                    Block::Paragraph(paragraph) => {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(&paragraph);
                    }
                    other => {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(&crate::render::markdown(std::slice::from_ref(&other)));
                    }
                }
            }
            if !text.is_empty() || !nested.is_empty() {
                items.push(ListItem {
                    depth,
                    ordered,
                    label: None,
                    text,
                });
            }
            items.append(&mut nested);
            child = next;
        }
    }

    fn is_data_table(&self, index: u32) -> bool {
        let node = self.document.nodes[index as usize];
        if node.flags & PRESENTATION != 0 {
            return false;
        }
        let mut rows = 0;
        let mut columns = 0;
        let mut cells = 0;
        let mut header = false;
        for child in &self.document.nodes[index as usize + 1..node.end as usize] {
            match child.tag {
                Tag::Table => return false,
                Tag::Tr => {
                    rows += 1;
                    cells = 0;
                }
                Tag::Td | Tag::Th => {
                    cells += 1;
                    columns = columns.max(cells);
                    header |= child.tag == Tag::Th;
                }
                Tag::Caption | Tag::Thead | Tag::Tfoot | Tag::Colgroup | Tag::Col => header = true,
                _ => {}
            }
        }
        if header {
            return rows > 0;
        }
        if rows <= 1 || columns <= 1 {
            return false;
        }
        rows >= 10 || columns > 4 || rows * columns > 10
    }

    fn table(&mut self, index: u32) -> Vec<Vec<String>> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let end = self.document.nodes[index as usize].end;
        let mut child = index + 1;
        while child < end {
            let node = self.document.nodes[child as usize];
            if self.skipped(child) {
                child = node.end;
                continue;
            }
            match node.tag {
                Tag::Tr => rows.push(Vec::new()),
                Tag::Td | Tag::Th => {
                    let mut inner = self.nested();
                    inner.children(child);
                    let cell: Vec<String> = inner
                        .finish()
                        .iter()
                        .map(|block| crate::render::markdown(std::slice::from_ref(block)))
                        .collect();
                    if rows.is_empty() {
                        rows.push(Vec::new());
                    }
                    if let Some(row) = rows.last_mut() {
                        row.push(cell.join(" ").replace('\n', " "));
                    }
                    child = node.end;
                    continue;
                }
                Tag::Caption => {
                    let mut inner = self.nested();
                    inner.children(child);
                    let blocks = inner.finish();
                    self.blocks.extend(blocks);
                    child = node.end;
                    continue;
                }
                _ => {}
            }
            child += 1;
        }
        rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
        rows
    }
}

/// Drops headings that introduce nothing: those at the end and those followed by a heading
/// of the same or a higher level.
fn drop_empty_sections(blocks: &mut Vec<Block>) {
    let mut next_level = 0;
    let mut index = blocks.len();
    while index > 0 {
        index -= 1;
        if let Block::Heading { level, .. } = blocks[index] {
            if next_level == 0 || next_level <= level {
                blocks.remove(index);
                continue;
            }
            next_level = level;
        } else {
            next_level = u8::MAX;
        }
    }
}

fn is_inline_image(source: &str) -> bool {
    source
        .trim_start()
        .get(.."data:image/".len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:image/"))
}

fn destination(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len());
    for ch in url.chars() {
        match ch {
            ' ' => escaped.push_str("%20"),
            '(' => escaped.push_str("%28"),
            ')' => escaped.push_str("%29"),
            '<' => escaped.push_str("%3C"),
            '>' => escaped.push_str("%3E"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
enum Gap {
    #[default]
    None,
    Space,
    Line,
}

#[derive(Debug, PartialEq, Eq)]
enum Mark {
    Bold,
    Italic,
    Strike,
    Link(String),
    /// A mark that writes nothing, such as a link nested in a link.
    Plain,
}

impl Mark {
    fn opener(&self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "*",
            Self::Strike => "~~",
            Self::Link(_) => "[",
            Self::Plain => "",
        }
    }
}

/// Builds one block's inline Markdown, opening marks only around visible text.
#[derive(Debug, Default)]
struct Inline {
    out: String,
    space: Gap,
    marks: Vec<(Mark, bool)>,
}

impl Inline {
    fn enter(&mut self, mark: Mark) {
        let duplicate = match &mark {
            Mark::Link(_) => self
                .marks
                .iter()
                .any(|(open, _)| matches!(open, Mark::Link(_))),
            Mark::Plain => false,
            mark => self.marks.iter().any(|(open, _)| open == mark),
        };
        self.marks
            .push((if duplicate { Mark::Plain } else { mark }, false));
    }

    fn exit(&mut self) {
        if let Some((mark, true)) = self.marks.pop() {
            self.close(&mark);
        }
    }

    fn close(&mut self, mark: &Mark) {
        match mark {
            Mark::Link(destination_url) => {
                self.out.push_str("](");
                self.out.push_str(&destination(destination_url));
                self.out.push(')');
            }
            mark => self.out.push_str(mark.opener()),
        }
    }

    fn space(&mut self, space: Gap) {
        self.space = self.space.max(space);
    }

    fn visible(&mut self) {
        if !self.out.is_empty() {
            match self.space {
                Gap::None => {}
                Gap::Space => self.out.push(' '),
                Gap::Line => self.out.push('\n'),
            }
        }
        self.space = Gap::None;
        for index in 0..self.marks.len() {
            if !self.marks[index].1 {
                self.marks[index].1 = true;
                let opener = self.marks[index].0.opener();
                self.out.push_str(opener);
            }
        }
    }

    fn raw(&mut self, markdown: &str) {
        self.visible();
        self.out.push_str(markdown);
    }

    fn code(&mut self, code: &str) {
        let code: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
        if code.is_empty() {
            return;
        }
        let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(longest + 1);
        let pad = if code.starts_with('`') || code.ends_with('`') {
            " "
        } else {
            ""
        };
        self.raw(&format!("{fence}{pad}{code}{pad}{fence}"));
    }

    fn text(&mut self, text: &str) {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch.is_whitespace() {
                self.space(Gap::Space);
                continue;
            }
            if matches!(
                ch,
                '\u{ad}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
            ) {
                continue;
            }
            self.visible();
            let escape = match ch {
                '\\' | '*' | '`' => true,
                '_' => {
                    let before = self.out.chars().last().is_some_and(char::is_alphanumeric);
                    let after = chars.peek().is_some_and(|next| next.is_alphanumeric());
                    !(before && after)
                }
                '<' => chars.peek().is_some_and(|next| {
                    next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?')
                }),
                '[' | ']' => self
                    .marks
                    .iter()
                    .any(|(mark, _)| matches!(mark, Mark::Link(_))),
                _ => false,
            };
            if escape {
                self.out.push('\\');
            }
            self.out.push(ch);
        }
    }

    /// Returns the block's Markdown and starts a new block, reopening marks still in effect.
    fn take(&mut self) -> String {
        for index in (0..self.marks.len()).rev() {
            if self.marks[index].1 {
                let mark = std::mem::replace(&mut self.marks[index].0, Mark::Plain);
                self.close(&mark);
                self.marks[index] = (mark, false);
            }
        }
        self.space = Gap::None;
        let mut text = std::mem::take(&mut self.out);
        escape_line_starts(&mut text);
        text
    }
}

fn escape_line_starts(text: &mut String) {
    if !text.contains(['#', '>', '-', '+', '=', '.', ')']) {
        return;
    }
    let mut escaped = String::with_capacity(text.len() + 8);
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            escaped.push('\n');
        }
        let bytes = line.as_bytes();
        let digits = bytes
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let ordered = digits > 0
            && digits <= 9
            && matches!(bytes.get(digits), Some(b'.' | b')'))
            && bytes.get(digits + 1).is_none_or(|&byte| byte == b' ');
        if ordered {
            escaped.push_str(&line[..digits]);
            escaped.push('\\');
            escaped.push_str(&line[digits..]);
            continue;
        }
        let marker = match bytes.first() {
            Some(b'#' | b'>') => true,
            Some(b'-' | b'+' | b'=') => bytes
                .get(1)
                .is_none_or(|&byte| byte == b' ' || byte == bytes[0]),
            _ => false,
        };
        if marker {
            escaped.push('\\');
        }
        escaped.push_str(line);
    }
    *text = escaped;
}
