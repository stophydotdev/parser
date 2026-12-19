use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use quick_xml::events::BytesStart;

use super::package::OdfFile;
use super::styles::{LIST_LEVELS, ListStyle, Marker, NumberFormat, Styles};
use super::xml::{Body, attribute, count};
use super::{Budget, budget};
use crate::formats::rtf::pages::is_heading_like;
use crate::model::{Block, ListItem};
use crate::render::{self, Emphasis, Inline};
use crate::{ParseError, Stop};

/// Rows and columns a single table cell may repeat into.
const MAX_REPEAT: u32 = 1024;
/// Headings longer than this are numbered body paragraphs set in a heading style.
const MAX_HEADING_CHARS: usize = 200;

/// Converts the text content of a document body or a shape into blocks: paragraphs and
/// headings with inline formatting, numbered and bulleted lists, tables, notes, and the
/// images and text boxes anchored in the text.
pub(super) struct Flow {
    stack: Vec<Frame>,
    root: Sink,
    /// Completed pages, when the flow splits at page breaks.
    pages: Option<Vec<Vec<Block>>>,
    break_pending: bool,
    /// Whether text is written without emphasis, as in slide titles.
    pub plain: bool,
    lists: Lists,
    footnotes: Vec<Block>,
    endnotes: Vec<Block>,
    note_labels: HashSet<String>,
    /// Embedded charts, by object name, to place where the document shows them.
    pub charts: HashMap<String, Vec<Block>>,
    /// Characters of page-level body text per font size, to find the body text size.
    sizes: HashMap<Size, usize>,
    /// The font size of the first styled heading at each level.
    heading_sizes: BTreeMap<u8, Size>,
    candidates: Vec<Candidate>,
    /// The font size and plain text of the first page-level paragraph since the last take.
    first: Option<(Size, String)>,
    /// The largest font size of any text since the last take.
    top: Size,
    /// Whether a paragraph has been written since the last take.
    led: bool,
    budget: Budget,
}

enum Frame {
    Transparent,
    Paragraph(Box<Paragraph>),
    Span(Emphasis, Size),
    Link,
    Note(Note),
    Citation(String),
    List(List),
    Item(Item),
    Table(Table),
    Row(Row),
    Cell(Cell),
    Shape(Shape),
    Alt {
        description: bool,
        text: String,
    },
    /// The generated entries of a table of contents or another index.
    Index,
}

struct Paragraph {
    inline: Inline,
    role: Role,
    emphasis: Emphasis,
    /// The emphasis of the last text with letters or digits, which punctuation keeps so that
    /// a bold colon adds no delimiters of its own.
    shown: Emphasis,
    size: Size,
    largest: Size,
    floating: Vec<Block>,
    break_after: bool,
}

/// What a paragraph becomes.
enum Role {
    /// Body text, with its text without formatting when it is page-level and may be a heading.
    Body(Option<Inline>),
    Heading(u8, Option<Label>),
    /// The paragraph that starts a list item at a depth, with the marker it shows, if any.
    Item(u8, Option<Label>),
    /// A later paragraph of the list item at a depth.
    More(u8),
}

/// A font size in hundredths of a millimeter; zero when unknown.
pub(super) type Size = u32;

/// A short page-level paragraph that becomes a heading if its font is larger than body text.
struct Candidate {
    page: usize,
    index: usize,
    size: Size,
    heading: String,
}

struct Note {
    endnote: bool,
    label: String,
    body: Sink,
}

struct List {
    /// Lists enclosing this one within the same list.
    depth: u8,
    style: Option<String>,
    id: Option<String>,
    continues: Continue,
    counters: Option<Counters>,
}

enum Continue {
    No,
    Style,
    Id(String),
}

struct Item {
    header: bool,
    start: Option<u32>,
    paragraphs: usize,
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<Vec<Block>>>,
    break_after: bool,
}

struct Row {
    cells: Vec<Vec<Block>>,
    text: usize,
    repeat: u32,
}

struct Cell {
    sink: Sink,
    repeat: u32,
}

#[derive(Default)]
struct Shape {
    sink: Sink,
    image: bool,
    title: String,
    description: String,
}

/// The last number used at each list level, or `None` before the level starts.
type Counters = [Option<u32>; LIST_LEVELS];

#[derive(Default)]
struct Lists {
    by_style: HashMap<String, Counters>,
    by_id: HashMap<String, Counters>,
    outline: Counters,
}

enum Label {
    Bullet,
    Number(String),
}

/// Blocks in order, with list items held back until a block of another kind ends the list.
#[derive(Default)]
struct Sink {
    blocks: Vec<Block>,
    items: Vec<ListItem>,
}

impl Sink {
    fn push(&mut self, block: Block) {
        self.flush();
        self.blocks.push(block);
    }

    /// Text inside a list that starts no item: a later paragraph of the last item, or an
    /// unmarked item that reads as the next line of a shallower item. Anything else is a
    /// paragraph.
    fn continuation(&mut self, depth: u8, text: String, same_item: bool) {
        match self.items.last_mut() {
            Some(item) if item.depth < depth || (same_item && item.depth == depth) => {
                item.text.push('\n');
                item.text.push_str(&text);
            }
            _ => self.push(Block::Paragraph(text)),
        }
    }

    fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.items.is_empty()
    }

    /// Ends the list being gathered, with depths measured from its shallowest item.
    fn flush(&mut self) {
        let shallowest = self.items.iter().map(|item| item.depth).min().unwrap_or(0);
        for item in &mut self.items {
            item.depth -= shallowest;
        }
        if !self.items.is_empty() {
            self.blocks
                .push(Block::List(std::mem::take(&mut self.items)));
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.flush();
        self.blocks
    }
}

impl Flow {
    /// A flow that splits into pages at explicit page breaks when `paged`.
    pub(super) fn new(paged: bool) -> Self {
        Self {
            stack: Vec::new(),
            root: Sink::default(),
            pages: paged.then(Vec::new),
            break_pending: false,
            plain: false,
            lists: Lists::default(),
            footnotes: Vec::new(),
            endnotes: Vec::new(),
            note_labels: HashSet::new(),
            charts: HashMap::new(),
            sizes: HashMap::new(),
            heading_sizes: BTreeMap::new(),
            candidates: Vec::new(),
            first: None,
            top: 0,
            led: false,
            budget: budget(),
        }
    }

    /// The blocks written so far, leaving the flow empty, with the font size and plain text of
    /// their first paragraph when it stands alone at the top level, and the largest font size
    /// of any text. List numbering restarts, as each shape on a slide holds its own text.
    pub(super) fn take(&mut self) -> (Vec<Block>, Option<(Size, String)>, Size) {
        self.lists = Lists::default();
        self.led = false;
        let blocks = std::mem::take(&mut self.root).finish();
        (blocks, self.first.take(), std::mem::take(&mut self.top))
    }

    /// The pages of a paged flow, with endnotes on the last page.
    pub(super) fn finish(mut self) -> Vec<Vec<Block>> {
        self.split();
        let mut pages = self.pages.take().unwrap_or_default();
        promote(
            &mut pages,
            self.candidates,
            &self.sizes,
            &self.heading_sizes,
        );
        match pages.last_mut() {
            Some(page) => page.extend(self.endnotes),
            None if !self.endnotes.is_empty() => pages.push(self.endnotes),
            None => {}
        }
        pages
    }

    fn split(&mut self) {
        self.break_pending = false;
        if self.root.is_empty() && self.footnotes.is_empty() {
            return;
        }
        let mut page = std::mem::take(&mut self.root).finish();
        page.append(&mut self.footnotes);
        if let Some(pages) = &mut self.pages {
            pages.push(page);
        }
    }

    /// Whether blocks written now land on the page rather than in a cell, note or shape.
    fn at_root(&self) -> bool {
        !self.stack.iter().any(|frame| {
            matches!(
                frame,
                Frame::Note(_) | Frame::Table(_) | Frame::Cell(_) | Frame::Shape(_)
            )
        })
    }

    fn page_break(&mut self, before: bool) {
        if self.pages.is_some() && (before || self.break_pending) && self.at_root() {
            self.split();
        }
    }

    fn sink(&mut self) -> &mut Sink {
        let sink = self.stack.iter_mut().rev().find_map(|frame| match frame {
            Frame::Note(note) => Some(&mut note.body),
            Frame::Cell(cell) => Some(&mut cell.sink),
            Frame::Shape(shape) => Some(&mut shape.sink),
            _ => None,
        });
        sink.unwrap_or(&mut self.root)
    }

    /// Writes a block after the paragraph it is anchored in, or else into the current sink.
    fn place(&mut self, block: Block) {
        match paragraph(&mut self.stack) {
            Some(paragraph) => paragraph.floating.push(block),
            None => self.sink().push(block),
        }
    }

    fn close_paragraph(&mut self, paragraph: Paragraph) -> Result<(), ParseError> {
        let Paragraph {
            inline,
            role,
            floating,
            break_after,
            largest,
            ..
        } = paragraph;
        let text = inline.finish();
        self.budget.text(text.len())?;
        if let Role::Heading(level, _) = role
            && largest > 0
        {
            self.heading_sizes.entry(level).or_insert(largest);
        }
        let page = self.pages.as_ref().map_or(0, Vec::len);
        if !text.is_empty() {
            self.top = self.top.max(largest);
        }
        let paged = self.pages.is_some();
        let first = !self.led && !text.is_empty();
        self.led |= !text.is_empty();
        let sink = self.sink();
        match role {
            _ if text.is_empty() => {}
            Role::Body(Some(bare)) => {
                let heading = bare.finish();
                sink.flush();
                let index = sink.blocks.len();
                sink.blocks.push(Block::Paragraph(text));
                if !paged {
                    if first {
                        self.first = Some((largest, heading));
                    }
                } else if largest > 0 && is_heading_like(&heading) {
                    self.candidates.push(Candidate {
                        page,
                        index,
                        size: largest,
                        heading,
                    });
                }
            }
            Role::Body(None) => sink.push(Block::Paragraph(text)),
            Role::Heading(level, label) => {
                let text = match label {
                    Some(Label::Number(label)) => format!("{label} {text}"),
                    _ => text,
                };
                if text.chars().count() > MAX_HEADING_CHARS {
                    sink.push(Block::Paragraph(text));
                } else {
                    sink.push(Block::Heading { level, text });
                }
            }
            Role::Item(depth, Some(label)) => {
                let label = match label {
                    Label::Number(number) => Some(number),
                    Label::Bullet => None,
                };
                sink.items.push(ListItem {
                    depth,
                    ordered: label.is_some(),
                    label,
                    text,
                });
            }
            Role::Item(depth, None) => sink.continuation(depth, text, false),
            Role::More(depth) => sink.continuation(depth, text, true),
        }
        for block in floating {
            self.place(block);
        }
        if break_after && self.at_root() {
            self.break_pending = true;
        }
        Ok(())
    }

    fn cite(&mut self, citation: &str) {
        let mut label: String = citation
            .chars()
            .filter(|char| char.is_alphanumeric() || matches!(char, '-' | '_' | '*'))
            .collect();
        if label.is_empty() {
            label = (self.note_labels.len() + 1).to_string();
        }
        let base = label.clone();
        let mut suffix = 1;
        while !self.note_labels.insert(label.clone()) {
            suffix += 1;
            label = format!("{base}-{suffix}");
        }
        if let Some((top, outer)) = self.stack.split_last_mut() {
            if let Frame::Note(note) = top {
                note.label.clone_from(&label);
            }
            if let Some(paragraph) = paragraph(outer) {
                paragraph.inline.raw(&format!("[^{label}]"));
            }
        }
    }

    fn open_paragraph(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Option<Frame> {
        let style = styles.paragraph(attribute(element, "text:style-name").as_deref());
        if style.hidden {
            return None;
        }
        self.page_break(style.break_before);
        let heading = if element.name().as_ref() == "text:h" {
            let level = attribute(element, "text:outline-level")
                .and_then(|level| level.trim().parse::<u8>().ok())
                .or(style.heading)
                .unwrap_or(1);
            Some(level.clamp(1, 6))
        } else {
            style.heading
        };
        let item = match self.stack.last() {
            Some(Frame::Index) if heading.is_none() => Some(Role::Item(0, Some(Label::Bullet))),
            _ => self.item_paragraph(styles, style.list_style),
        };
        let role = match (heading, item) {
            (Some(level), Some(Role::Item(_, label))) => Role::Heading(level, label),
            (Some(level), Some(_)) => Role::Heading(level, None),
            (Some(level), None) => {
                let numbered = attribute(element, "text:is-list-header").as_deref() != Some("true")
                    && style
                        .list_style
                        .is_none_or(|list| Some(list) == styles.outline());
                let levels = styles.outline().and_then(|outline| styles.list(outline));
                let label = match levels {
                    Some(levels) if numbered => {
                        number(Some(levels), &mut self.lists.outline, level - 1, None)
                    }
                    _ => None,
                };
                Role::Heading(level, label)
            }
            (None, Some(item)) => item,
            (None, None) => {
                let shapes = self
                    .stack
                    .iter()
                    .filter(|frame| matches!(frame, Frame::Shape(_)))
                    .count();
                let page_level = shapes == usize::from(self.pages.is_none())
                    && !self.stack.iter().any(|frame| {
                        matches!(frame, Frame::Note(_) | Frame::Table(_) | Frame::Cell(_))
                    });
                Role::Body(page_level.then(Inline::default))
            }
        };
        Some(Frame::Paragraph(Box::new(Paragraph {
            inline: Inline::default(),
            role,
            emphasis: style.emphasis,
            shown: Emphasis::default(),
            size: style.size.map_or(0, size),
            largest: 0,
            floating: Vec::new(),
            break_after: style.break_after,
        })))
    }

    /// Spans, links and spacing inside a paragraph.
    fn open_inline(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Option<Frame> {
        let name = element.name();
        let text = (name.as_ref() == "text:span")
            .then(|| styles.text(attribute(element, "text:style-name").as_deref()));
        if text.is_some_and(|text| text.hidden) {
            return None;
        }
        let href = attribute(element, "xlink:href").unwrap_or_default();
        let Some(paragraph) = paragraph(&mut self.stack) else {
            return matches!(name.as_ref(), "text:span" | "text:a" | "draw:a")
                .then_some(Frame::Transparent);
        };
        match name.as_ref() {
            "text:span" => {
                let (outer, outer_size) = (paragraph.emphasis, paragraph.size);
                if let Some(text) = text {
                    paragraph.emphasis = text.apply(outer);
                    paragraph.size = text.size.map_or(outer_size, size);
                }
                Some(Frame::Span(outer, outer_size))
            }
            "text:a" | "draw:a" if !href.is_empty() && !href.starts_with('#') => {
                paragraph.inline.start_link(&href);
                Some(Frame::Link)
            }
            "text:a" | "draw:a" => Some(Frame::Transparent),
            "text:line-break" if !matches!(paragraph.role, Role::Heading(..)) => {
                paragraph.inline.line_break();
                if let Role::Body(bare) = &mut paragraph.role {
                    *bare = None;
                }
                None
            }
            _ => {
                paragraph.inline.text(" ", paragraph.shown);
                if let Role::Body(Some(bare)) = &mut paragraph.role {
                    bare.text(" ", Emphasis::default());
                }
                None
            }
        }
    }

    fn open_table(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Option<Frame> {
        let repeat = |name| count(element, name).min(MAX_REPEAT);
        match element.name().as_ref() {
            "table:table" => {
                let (before, after, _) =
                    styles.table(attribute(element, "table:style-name").as_deref());
                self.page_break(before);
                Some(Frame::Table(Table {
                    break_after: after,
                    ..Table::default()
                }))
            }
            "table:table-row" => Some(Frame::Row(Row {
                cells: Vec::new(),
                text: 0,
                repeat: repeat("table:number-rows-repeated"),
            })),
            "table:table-cell" => Some(Frame::Cell(Cell {
                sink: Sink::default(),
                repeat: repeat("table:number-columns-repeated"),
            })),
            _ => {
                if let Some(Frame::Row(row)) = self.stack.last_mut() {
                    let covered = repeat("table:number-columns-repeated");
                    row.cells.extend((0..covered).map(|_| Vec::new()));
                }
                None
            }
        }
    }

    fn open_list(&self, element: &BytesStart<'_>) -> Frame {
        let parent = match self
            .stack
            .iter()
            .rev()
            .find(|frame| !matches!(frame, Frame::Item(_) | Frame::Transparent))
        {
            Some(Frame::List(list)) => Some(list),
            _ => None,
        };
        let style = attribute(element, "text:style-name")
            .map(Cow::into_owned)
            .or_else(|| parent.and_then(|list| list.style.clone()));
        let continues = if parent.is_some() {
            Continue::No
        } else if let Some(id) = attribute(element, "text:continue-list") {
            Continue::Id(id.into_owned())
        } else if attribute(element, "text:continue-numbering").as_deref() == Some("true") {
            Continue::Style
        } else {
            Continue::No
        };
        Frame::List(List {
            depth: parent.map_or(0, |list| list.depth.saturating_add(1)),
            style,
            id: attribute(element, "xml:id").map(Cow::into_owned),
            continues,
            counters: None,
        })
    }

    /// The role of a paragraph directly inside a list item, numbering the item when the
    /// paragraph starts it.
    fn item_paragraph(&mut self, styles: &Styles, paragraph_style: Option<&str>) -> Option<Role> {
        let Self { stack, lists, .. } = self;
        let item_index = stack
            .iter()
            .rposition(|frame| !matches!(frame, Frame::Transparent))?;
        let Some(Frame::Item(item)) = stack.get_mut(item_index) else {
            return None;
        };
        item.paragraphs += 1;
        let (first, header, start) = (item.paragraphs == 1, item.header, item.start);
        let list_index = stack[..item_index]
            .iter()
            .rposition(|frame| matches!(frame, Frame::List(_)))?;
        let Some(Frame::List(list)) = stack.get(list_index) else {
            return None;
        };
        let depth = list.depth;
        if header {
            return Some(Role::Item(depth, None));
        }
        if !first {
            return Some(Role::More(depth));
        }
        let style = list
            .style
            .clone()
            .or_else(|| paragraph_style.map(str::to_owned));
        let Some(top) = stack[..=list_index]
            .iter_mut()
            .rev()
            .find_map(|frame| match frame {
                Frame::List(list) if list.depth == 0 => Some(list),
                _ => None,
            })
        else {
            return Some(Role::Item(depth, Some(Label::Bullet)));
        };
        if top.style.is_none() {
            top.style.clone_from(&style);
        }
        let counters = top.counters.get_or_insert_with(|| {
            match &top.continues {
                Continue::Id(id) => lists.by_id.get(id),
                Continue::Style => top
                    .style
                    .as_ref()
                    .and_then(|style| lists.by_style.get(style)),
                Continue::No => None,
            }
            .copied()
            .unwrap_or_default()
        });
        let levels = style.as_deref().and_then(|name| styles.list(name));
        Some(Role::Item(depth, number(levels, counters, depth, start)))
    }
}

impl Body for Flow {
    fn text(&mut self, text: &str) {
        if let Some(Frame::Citation(capture) | Frame::Alt { text: capture, .. }) =
            self.stack.last_mut()
        {
            capture.push_str(text);
            return;
        }
        let Some(paragraph) = paragraph(&mut self.stack) else {
            return;
        };
        let emphasis = if self.plain || matches!(paragraph.role, Role::Heading(..)) {
            Emphasis::default()
        } else if text.chars().any(char::is_alphanumeric) {
            paragraph.shown = paragraph.emphasis;
            paragraph.emphasis
        } else {
            paragraph.shown
        };
        paragraph.inline.text(text, emphasis);
        let visible = text.trim().len();
        if visible > 0 {
            paragraph.largest = paragraph.largest.max(paragraph.size);
        }
        if let Role::Body(Some(bare)) = &mut paragraph.role {
            bare.text(text, Emphasis::default());
            *self.sizes.entry(paragraph.size).or_default() += visible;
        }
    }

    fn open(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Result<bool, ParseError> {
        let name = element.name();
        let frame = match name.as_ref() {
            "text:p" | "text:h" => self.open_paragraph(element, styles),
            "text:span" | "text:a" | "draw:a" | "text:s" | "text:tab" | "text:line-break" => {
                self.open_inline(element, styles)
            }
            "table:table" | "table:table-row" | "table:table-cell" | "table:covered-table-cell" => {
                self.open_table(element, styles)
            }
            "text:note" => Some(Frame::Note(Note {
                endnote: attribute(element, "text:note-class").as_deref() == Some("endnote"),
                label: String::new(),
                body: Sink::default(),
            })),
            "text:note-citation" => Some(Frame::Citation(String::new())),
            "text:list" => Some(self.open_list(element)),
            name @ ("text:list-item" | "text:list-header") => Some(Frame::Item(Item {
                header: name == "text:list-header",
                start: attribute(element, "text:start-value")
                    .and_then(|value| value.trim().parse().ok()),
                paragraphs: 0,
            })),
            name if is_shape(name) => Some(Frame::Shape(Shape::default())),
            "draw:image" => {
                if let Some(Frame::Shape(shape)) = self.stack.last_mut() {
                    shape.image = true;
                }
                None
            }
            "draw:object" | "draw:object-ole" => match attribute(element, "xlink:href") {
                Some(href) => {
                    let name = href.trim_start_matches("./").trim_end_matches('/');
                    for block in self.charts.get(name).cloned().unwrap_or_default() {
                        self.place(block);
                    }
                    None
                }
                None => Some(Frame::Transparent),
            },
            name @ ("svg:title" | "svg:desc") => match self.stack.last() {
                Some(Frame::Shape(_)) => Some(Frame::Alt {
                    description: name == "svg:desc",
                    text: String::new(),
                }),
                _ => None,
            },
            "text:index-body" => Some(Frame::Index),
            "text:section" if attribute(element, "text:display").as_deref() == Some("none") => None,
            "text:hidden-paragraph" | "text:hidden-text"
                if attribute(element, "text:is-hidden").as_deref() != Some("false") =>
            {
                None
            }
            name if ignored(name) => None,
            _ => Some(Frame::Transparent),
        };
        let descend = frame.is_some();
        self.stack.extend(frame);
        Ok(descend)
    }

    fn close(&mut self, _: &Styles) -> Result<(), ParseError> {
        let Some(frame) = self.stack.pop() else {
            return Ok(());
        };
        match frame {
            Frame::Transparent | Frame::Item(_) | Frame::Index => {}
            Frame::Paragraph(paragraph) => self.close_paragraph(*paragraph)?,
            Frame::Span(outer, outer_size) => {
                if let Some(paragraph) = paragraph(&mut self.stack) {
                    paragraph.emphasis = outer;
                    paragraph.size = outer_size;
                }
            }
            Frame::Link => {
                if let Some(paragraph) = paragraph(&mut self.stack) {
                    paragraph.inline.end_link();
                }
            }
            Frame::Citation(text) => self.cite(&text),
            Frame::Note(note) => {
                let text = flatten(&note.body.finish());
                if !note.label.is_empty() && !text.is_empty() {
                    self.budget.text(text.len())?;
                    let definition = Block::Paragraph(format!("[^{}]: {text}", note.label));
                    if note.endnote {
                        self.endnotes.push(definition);
                    } else {
                        self.footnotes.push(definition);
                    }
                }
            }
            Frame::List(list) => {
                if let Some(counters) = list.counters {
                    if let Some(style) = list.style {
                        self.lists.by_style.insert(style, counters);
                    }
                    if let Some(id) = list.id {
                        self.lists.by_id.insert(id, counters);
                    }
                }
            }
            Frame::Row(row) => {
                if let Some(Frame::Table(table)) = self
                    .stack
                    .iter_mut()
                    .rev()
                    .find(|frame| matches!(frame, Frame::Table(_)))
                {
                    let copies = row.repeat as usize;
                    let expanded =
                        |each: usize| each.checked_mul(copies).ok_or(ParseError::TooLarge);
                    self.budget.cells(expanded(row.cells.len())?)?;
                    self.budget
                        .text(expanded(row.text)?.saturating_sub(row.text))?;
                    for _ in 0..row.repeat {
                        table.rows.push(row.cells.clone());
                    }
                }
            }
            Frame::Cell(cell) => {
                if let Some(Frame::Row(row)) = self.stack.last_mut() {
                    let blocks = cell.sink.finish();
                    let copies = cell.repeat as usize;
                    let text = flatten(&blocks).len();
                    let expanded = text.checked_mul(copies).ok_or(ParseError::TooLarge)?;
                    self.budget.text(expanded.saturating_sub(text))?;
                    row.text = row.text.saturating_add(expanded);
                    for _ in 1..cell.repeat {
                        row.cells.push(blocks.clone());
                    }
                    row.cells.push(blocks);
                }
            }
            Frame::Table(table) => {
                for block in table_blocks(table.rows) {
                    self.place(block);
                }
                if table.break_after && self.at_root() {
                    self.break_pending = true;
                }
            }
            Frame::Shape(shape) => {
                let alt = [shape.description, shape.title]
                    .into_iter()
                    .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
                    .find(|text| !text.is_empty());
                if shape.image
                    && let Some(alt) = alt
                {
                    self.place(Block::Image { alt });
                }
                for block in shape.sink.finish() {
                    self.place(block);
                }
            }
            Frame::Alt { description, text } => {
                if let Some(Frame::Shape(shape)) = self.stack.last_mut() {
                    if description {
                        shape.description = text;
                    } else {
                        shape.title = text;
                    }
                }
            }
        }
        Ok(())
    }
}

/// The paragraph that text written now belongs to, through any spans and links.
fn paragraph(stack: &mut [Frame]) -> Option<&mut Paragraph> {
    let mut frames = stack.iter_mut().rev();
    match frames.find(|frame| !matches!(frame, Frame::Span(..) | Frame::Link | Frame::Transparent))
    {
        Some(Frame::Paragraph(paragraph)) => Some(paragraph),
        _ => None,
    }
}

/// A font size in millimeters as a [`Size`].
fn size(millimeters: f64) -> Size {
    (millimeters * 100.0)
        .round()
        .clamp(0.0, f64::from(u32::MAX)) as Size
}

/// Turns candidates set in a font at least 15% larger than body text into headings. Their
/// level is the shallowest styled heading level whose font is no larger, or else their size
/// rank among the candidates.
fn promote(
    pages: &mut [Vec<Block>],
    candidates: Vec<Candidate>,
    sizes: &HashMap<Size, usize>,
    heading_sizes: &BTreeMap<u8, Size>,
) {
    let Some(body) = sizes
        .iter()
        .max_by_key(|(size, count)| (**count, std::cmp::Reverse(**size)))
        .map(|(size, _)| u64::from(*size))
    else {
        return;
    };
    let large = |size: Size| u64::from(size) * 100 >= body * 115;
    let mut ranked: Vec<Size> = candidates
        .iter()
        .map(|candidate| candidate.size)
        .filter(|size| large(*size))
        .collect();
    ranked.sort_unstable_by(|a, b| b.cmp(a));
    ranked.dedup();
    let deepest = heading_sizes.keys().max().copied();
    for candidate in candidates {
        if !large(candidate.size) {
            continue;
        }
        let level = match deepest {
            Some(deepest) => heading_sizes
                .iter()
                .filter(|(_, styled)| **styled <= candidate.size)
                .map(|(level, _)| *level)
                .min()
                .unwrap_or(deepest + 1),
            None => ranked
                .iter()
                .position(|ranked| *ranked == candidate.size)
                .map_or(1, |rank| u8::try_from(rank + 1).unwrap_or(6)),
        };
        if let Some(block) = pages
            .get_mut(candidate.page)
            .and_then(|page| page.get_mut(candidate.index))
        {
            *block = Block::Heading {
                level: level.min(6),
                text: candidate.heading,
            };
        }
    }
}

/// The drawing elements that hold text, an image or an embedded object.
pub(super) fn is_shape(name: &str) -> bool {
    matches!(
        name,
        "draw:frame"
            | "draw:custom-shape"
            | "draw:rect"
            | "draw:ellipse"
            | "draw:circle"
            | "draw:polygon"
            | "draw:polyline"
            | "draw:path"
            | "draw:regular-polygon"
            | "draw:caption"
            | "draw:connector"
            | "draw:line"
            | "draw:measure"
    )
}

/// Elements whose content the Markdown leaves out: comments, change tracking, declarations,
/// generated numbers, page number fields, index templates, the style sections of an embedded
/// object, and chart drawing parts.
fn ignored(name: &str) -> bool {
    matches!(
        name,
        "office:annotation"
            | "office:annotation-end"
            | "text:tracked-changes"
            | "text:number"
            | "text:sequence-decls"
            | "text:variable-decls"
            | "text:user-field-decls"
            | "text:dde-connection-decls"
            | "office:forms"
            | "office:binary-data"
            | "text:ruby-text"
            | "text:page-number"
            | "text:page-count"
            | "draw:plugin"
            | "draw:applet"
            | "draw:floating-frame"
            | "draw:enhanced-geometry"
            | "draw:glue-point"
            | "presentation:footer"
            | "presentation:header"
            | "presentation:date-time"
            | "table:table-columns"
            | "table:table-column"
            | "table:table-header-columns"
            | "table:table-column-group"
            | "text:soft-page-break"
            | "office:automatic-styles"
            | "office:styles"
            | "office:font-face-decls"
            | "office:meta"
            | "office:settings"
            | "chart:plot-area"
            | "chart:legend"
    ) || (name.starts_with("text:") && name.ends_with("-source"))
}

/// The charts embedded in a document, each as its title and data table, by object name.
pub(super) fn charts(
    document: &mut OdfFile<'_>,
    stop: Option<&Stop>,
) -> Result<HashMap<String, Vec<Block>>, ParseError> {
    let mut charts = HashMap::new();
    for object in document.objects() {
        let mut chart = Chart(Flow::new(false));
        let path = format!("{object}/content.xml");
        match document.part(&path, &mut Styles::default(), &mut chart, stop) {
            Ok(_) => {}
            Err(error @ (ParseError::TooLarge | ParseError::Stopped)) => return Err(error),
            Err(_) => continue,
        }
        let (blocks, ..) = chart.0.take();
        if !blocks.is_empty() {
            charts.insert(object, blocks);
        }
    }
    Ok(charts)
}

/// An embedded object read only when it is a chart.
struct Chart(Flow);

impl Body for Chart {
    fn open(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Result<bool, ParseError> {
        match element.name().as_ref() {
            "office:text" | "office:spreadsheet" | "office:presentation" | "office:drawing" => {
                Ok(false)
            }
            _ => self.0.open(element, styles),
        }
    }

    fn close(&mut self, styles: &Styles) -> Result<(), ParseError> {
        self.0.close(styles)
    }

    fn text(&mut self, text: &str) {
        self.0.text(text);
    }
}

/// Advances list counters for an item at `depth` and returns its label. Items at a level
/// restart the numbering of deeper levels.
fn number(
    levels: Option<&ListStyle>,
    counters: &mut Counters,
    depth: u8,
    start: Option<u32>,
) -> Option<Label> {
    let depth = usize::from(depth).min(LIST_LEVELS - 1);
    for counter in &mut counters[depth + 1..] {
        *counter = None;
    }
    let Some(levels) = levels else {
        return Some(Label::Bullet);
    };
    let level = &levels.levels[depth];
    let Marker::Number(_) = level.marker else {
        return (level.marker == Marker::Bullet).then_some(Label::Bullet);
    };
    let value =
        start.unwrap_or_else(|| counters[depth].map_or(level.start, |last| last.saturating_add(1)));
    counters[depth] = Some(value);
    let shown = usize::from(level.display_levels.max(1)).min(depth + 1);
    let numbers: Vec<String> = (depth + 1 - shown..=depth)
        .map(|index| {
            let level = &levels.levels[index];
            let format = match level.marker {
                Marker::Number(format) => format,
                _ => NumberFormat::Decimal,
            };
            format.format(counters[index].unwrap_or(level.start))
        })
        .collect();
    Some(Label::Number(format!(
        "{}{}{}",
        level.prefix,
        numbers.join("."),
        level.suffix
    )))
}

/// A table as Markdown, without its empty rows and columns. A table that uses one column gives
/// its cells' blocks instead, as for a box around a note, unless it is a form: short labels in
/// several rows beside empty fields, which keeps its columns.
fn table_blocks(rows: Vec<Vec<Vec<Block>>>) -> Vec<Block> {
    let grid: Vec<Vec<String>> = rows
        .iter()
        .map(|row| row.iter().map(|cell| flatten(cell)).collect())
        .collect();
    let columns = grid.iter().map(Vec::len).max().unwrap_or(0);
    let mut used: Vec<usize> = (0..columns)
        .filter(|&column| {
            grid.iter()
                .any(|row| row.get(column).is_some_and(|text| !text.is_empty()))
        })
        .collect();
    let filled: Vec<&Vec<String>> = grid
        .iter()
        .filter(|row| row.iter().any(|text| !text.is_empty()))
        .collect();
    let form = filled.len() >= 2
        && filled
            .iter()
            .flat_map(|row| row.iter())
            .all(|text| text.chars().count() <= 100);
    match used.len() {
        0 => return Vec::new(),
        1 if columns < 2 || !form => return rows.into_iter().flatten().flatten().collect(),
        1 => used = (0..columns).collect(),
        _ => {}
    }
    vec![Block::Table(
        filled
            .into_iter()
            .map(|row| {
                used.iter()
                    .map(|&column| row.get(column).cloned().unwrap_or_default())
                    .collect()
            })
            .collect(),
    )]
}

/// Blocks on one line, for a table cell or a note.
fn flatten(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for block in blocks {
        match block {
            Block::Table(rows) => parts.extend(
                rows.iter()
                    .map(|row| row.join(" ").trim().to_owned())
                    .filter(|row| !row.is_empty()),
            ),
            Block::Grid(rows) => parts.extend(
                rows.iter()
                    .flatten()
                    .map(|cell| cell.text.trim().to_owned())
                    .filter(|text| !text.is_empty()),
            ),
            block => parts.extend(
                render::markdown(std::slice::from_ref(block))
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned),
            ),
        }
    }
    parts.join(" ")
}
