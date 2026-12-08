pub(in crate::formats) mod blocks;

use std::collections::{BTreeMap, HashMap, HashSet};

use encoding_rs::Encoding;

use super::fields::Instruction;
use super::lexer::{Lexer, Token};
use super::pages::{Mark, paginate};
use super::table::{Merge, RowDefinition, Table};
use super::text::{Font, encoding};
use crate::ExtractError;
use crate::model::Block;
use crate::render::{Emphasis, Inline};

/// The deepest group nesting the parser follows.
const MAX_DEPTH: usize = 4096;
/// The most groups one document may open.
const MAX_GROUPS: usize = 1 << 24;
/// The most bytes of text one document may produce.
const MAX_TEXT: usize = 64 << 20;
const MAX_NAME: usize = 256;
const MAX_LABEL: usize = 64;
const MAX_PROPERTY: usize = 4096;
const MAX_LEVELS: usize = 9;
const DEFAULT_SIZE: u16 = 24;

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Vec<Block>>, ExtractError> {
    let mut parser = Parser {
        lexer: Lexer::new(bytes),
        skipped: SKIPPED
            .split_ascii_whitespace()
            .map(str::as_bytes)
            .collect(),
        ..Parser::default()
    };
    parser.run()?;
    parser.finish()
}

/// Where a group's text goes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Destination {
    #[default]
    Text,
    /// Groups whose own text is not content, such as picture data.
    Ignore,
    FontTable,
    Font,
    Stylesheet,
    Style,
    ListTable,
    List,
    ListLevel,
    Overrides,
    Override,
    Instruction,
    /// The number or bullet that `\listtext` or `\pntext` shows before a list item.
    Label,
    Property,
    PropertyName,
    PropertyValue,
}

impl Destination {
    fn reads_text(self) -> bool {
        !matches!(
            self,
            Self::Ignore
                | Self::Stylesheet
                | Self::ListTable
                | Self::List
                | Self::ListLevel
                | Self::Overrides
                | Self::Override
                | Self::Property
        )
    }
}

/// What closing a group finishes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum End {
    #[default]
    None,
    Font,
    Style,
    List,
    ListLevel,
    Override,
    Field,
    Note,
    TextBox,
    Picture,
    Shape,
    Property,
    Legacy,
}

#[derive(Clone, Copy, Debug)]
struct Character {
    emphasis: Emphasis,
    hidden: bool,
    caps: bool,
    underline: bool,
    size: u16,
    font: i32,
}

impl Default for Character {
    fn default() -> Self {
        Self {
            emphasis: Emphasis::default(),
            hidden: false,
            caps: false,
            underline: false,
            size: DEFAULT_SIZE,
            font: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ParagraphFormat {
    style: i32,
    outline: Option<u8>,
    list: i32,
    level: u8,
    /// Table nesting depth, 0 outside tables.
    depth: u8,
    break_before: bool,
    /// Left indent in twips.
    indent: i32,
    /// A list paragraph in the numbering of Word 6 and WordPad, which `\pn` sets.
    legacy: Option<Legacy>,
}

#[derive(Clone, Copy, Debug)]
struct Legacy {
    ordered: bool,
    level: u8,
}

/// Formatting and destination, saved when a group opens and restored when it closes.
#[derive(Clone, Copy, Debug)]
struct State {
    destination: Destination,
    end: End,
    character: Character,
    paragraph: ParagraphFormat,
    /// Fallback characters that follow each `\uN`.
    unicode_skip: u8,
    /// Inside `\nesttableprops`, where row definitions describe nested tables.
    nested_row: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            destination: Destination::Text,
            end: End::None,
            character: Character::default(),
            paragraph: ParagraphFormat::default(),
            unicode_skip: 1,
            nested_row: false,
        }
    }
}

#[derive(Debug, Default)]
struct Style {
    /// The heading level, 0 for a document title.
    heading: Option<u8>,
    list: i32,
    level: u8,
}

/// The font, style, list or override that a table group is defining.
#[derive(Debug, Default)]
struct Entry {
    name: String,
    font: Option<i32>,
    charset: Option<i32>,
    code_page: Option<i32>,
    paragraph_style: bool,
    list: i32,
    levels: Vec<i32>,
    format: i32,
    override_list: i32,
}

#[derive(Debug, Default)]
struct Paragraph {
    text: Inline,
    plain: String,
    label: Option<String>,
    /// Font sizes in half-points and the bytes of text set in each.
    sizes: BTreeMap<u16, usize>,
    /// Holds a link, note reference or image, so it is never promoted to a heading.
    raw: bool,
    /// The rest of a paragraph after a page break, which is body text.
    continued: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Kind {
    #[default]
    Body,
    Footnote,
    Endnote,
    TextBox,
}

/// The body, or a footnote or text box read in the middle of a body paragraph.
#[derive(Debug, Default)]
struct Context {
    kind: Kind,
    paragraph: Paragraph,
    tables: Vec<Table>,
    marks: Vec<Mark>,
    /// Text box content, placed after the paragraph that anchors it.
    floating: Vec<Mark>,
}

#[derive(Debug)]
struct Field {
    instruction: Instruction,
    /// Where the field's result goes.
    parent: Destination,
    /// The length of the paragraph's text when the field began.
    start: usize,
    link: bool,
}

/// A picture or shape, whose alternative text may come from its properties.
#[derive(Debug)]
struct Media {
    alt: String,
    shape: bool,
    picture: bool,
    visible: bool,
}

#[derive(Default)]
struct Parser<'a> {
    lexer: Lexer<'a>,
    state: State,
    stack: Vec<State>,
    groups: usize,
    starred: bool,
    /// Bytes waiting to be decoded in the current font.
    pending: Vec<u8>,
    /// Fallback characters left to skip after `\uN`.
    fallback: u8,
    surrogate: Option<u32>,
    /// The `\ansicpg` code page, which decodes text in fonts without their own.
    code_page: i32,
    default_font: i32,
    fonts: HashMap<i32, Font>,
    styles: HashMap<i32, Style>,
    lists: HashMap<i32, Vec<i32>>,
    overrides: HashMap<i32, i32>,
    entry: Entry,
    fields: Vec<Field>,
    media: Vec<Media>,
    /// The list kind of the `\pn` group being read.
    legacy: Option<Legacy>,
    /// Where the Unicode text of an `\upr` group goes; its ANSI text is ignored.
    unicode_destination: Option<Destination>,
    property: (String, String),
    rows: Vec<RowDefinition>,
    defining: usize,
    body: Context,
    nested: Vec<Context>,
    footnotes: u32,
    /// Footnotes cited in content not yet placed, which belong to the page it lands on.
    footnotes_waiting: Vec<String>,
    endnotes: Vec<String>,
    /// A section break waits for the next content, and breaks the page unless the
    /// next section's properties say otherwise.
    section: Option<bool>,
    sizes: HashMap<u16, usize>,
    heading_sizes: BTreeMap<u8, u16>,
    title: bool,
    text_bytes: usize,
    skipped: HashSet<&'static [u8]>,
    /// Table cells laid out so far, across the document.
    cells: usize,
}

impl<'a> Parser<'a> {
    fn default_page(&self) -> &'static Encoding {
        encoding(self.code_page).unwrap_or(encoding_rs::WINDOWS_1252)
    }

    fn run(&mut self) -> Result<(), ExtractError> {
        while let Some(token) = self.lexer.next() {
            match token {
                Token::Open => self.open()?,
                Token::Close if self.stack.len() == 1 => break,
                Token::Close => self.close()?,
                Token::Text(text) => self.text(text)?,
                Token::Hex(byte) => {
                    if self.fallback > 0 {
                        self.fallback -= 1;
                    } else if self.state.destination.reads_text() {
                        self.pending.push(byte);
                    }
                }
                Token::Word(b"u", Some(value)) => {
                    self.flush()?;
                    self.unicode(value)?;
                }
                Token::Word(..) | Token::Symbol(_) if self.fallback > 0 => self.fallback -= 1,
                Token::Word(name, parameter) => {
                    self.flush()?;
                    self.word(name, parameter)?;
                }
                Token::Symbol(symbol) => self.symbol(symbol)?,
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<Vec<Block>>, ExtractError> {
        self.flush()?;
        while self.stack.len() > 1 {
            self.close()?;
        }
        self.end_paragraph(self.state.paragraph)?;
        self.close_tables(0)?;
        let notes = self.footnotes_waiting.drain(..).map(Mark::Note);
        self.body.marks.extend(notes);
        Ok(paginate(
            self.body.marks,
            self.endnotes,
            self.title,
            &self.sizes,
            &self.heading_sizes,
        ))
    }

    fn current(&mut self) -> &mut Context {
        self.nested.last_mut().unwrap_or(&mut self.body)
    }

    fn font(&self) -> Font {
        self.fonts
            .get(&self.state.character.font)
            .copied()
            .unwrap_or(Font::Text(self.default_page()))
    }

    fn open(&mut self) -> Result<(), ExtractError> {
        self.flush()?;
        self.fallback = 0;
        self.groups += 1;
        if self.groups > MAX_GROUPS || self.stack.len() >= MAX_DEPTH {
            return Err(ExtractError::TooLarge);
        }
        let mut child = self.state;
        child.end = End::None;
        match self.state.destination {
            Destination::FontTable => {
                child.destination = Destination::Font;
                child.end = End::Font;
                self.entry.font = None;
            }
            Destination::Stylesheet => {
                child.destination = Destination::Style;
                child.end = End::Style;
                self.entry.name.clear();
                self.entry.paragraph_style = true;
            }
            _ => {}
        }
        self.stack.push(std::mem::replace(&mut self.state, child));
        Ok(())
    }

    fn close(&mut self) -> Result<(), ExtractError> {
        self.flush()?;
        self.fallback = 0;
        let Some(parent) = self.stack.pop() else {
            return Ok(());
        };
        let closing = std::mem::replace(&mut self.state, parent);
        match closing.end {
            End::Style if !self.entry.name.ends_with(';') => self.commit_style(&closing),
            End::None | End::Style => {}
            End::Font => self.commit_font(),
            End::List => {
                let levels = std::mem::take(&mut self.entry.levels);
                self.lists.insert(self.entry.list, levels);
            }
            End::ListLevel => {
                if self.entry.levels.len() < MAX_LEVELS {
                    self.entry.levels.push(self.entry.format);
                }
            }
            End::Override => {
                self.overrides
                    .insert(closing.paragraph.list, self.entry.override_list);
            }
            End::Field => self.end_field()?,
            End::Note => self.end_note(closing.paragraph)?,
            End::TextBox => self.end_text_box(closing.paragraph)?,
            End::Picture => self.end_picture(),
            End::Shape => self.end_shape(),
            End::Property => self.end_property(),
            End::Legacy => self.state.paragraph.legacy = self.legacy.take(),
        }
        Ok(())
    }

    /// Skips the group just opened.
    fn skip(&mut self) -> Result<(), ExtractError> {
        self.lexer.skip_group();
        self.close()
    }

    fn text(&mut self, mut text: &[u8]) -> Result<(), ExtractError> {
        if self.fallback > 0 {
            let skipped = usize::from(self.fallback).min(text.len());
            self.fallback -= u8::try_from(skipped).unwrap_or(self.fallback);
            text = &text[skipped..];
        }
        if text.is_empty() || !self.state.destination.reads_text() {
            return Ok(());
        }
        if self.pending.is_empty()
            && text.is_ascii()
            && self.font().is_text()
            && let Ok(text) = std::str::from_utf8(text)
        {
            return self.put(text);
        }
        self.pending.extend_from_slice(text);
        Ok(())
    }

    /// Decodes the pending bytes in the current font.
    fn flush(&mut self) -> Result<(), ExtractError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        self.font().decode(&self.pending, &mut text);
        self.pending.clear();
        self.put(&text)
    }

    fn unicode(&mut self, value: i32) -> Result<(), ExtractError> {
        self.fallback = self.state.unicode_skip;
        let Ok(code) = u32::try_from(if value < 0 { value + 0x10000 } else { value }) else {
            return Ok(());
        };
        let high = self.surrogate.take();
        let ch = match code {
            0xD800..=0xDBFF => {
                self.surrogate = Some(code);
                return Ok(());
            }
            0xDC00..=0xDFFF => high
                .and_then(|high| char::from_u32(0x10000 + ((high - 0xD800) << 10) + code - 0xDC00)),
            0xF000..=0xF0FF => self.font().private_use(code),
            _ => char::from_u32(code),
        };
        match ch {
            Some(ch) if !ch.is_control() || ch == '\t' => self.put(ch.encode_utf8(&mut [0; 4])),
            _ => Ok(()),
        }
    }

    fn symbol(&mut self, symbol: u8) -> Result<(), ExtractError> {
        if matches!(symbol, b'\\' | b'{' | b'}') {
            if self.state.destination.reads_text() {
                self.pending.push(symbol);
            }
            return Ok(());
        }
        self.flush()?;
        match symbol {
            b'*' => self.starred = true,
            b'~' => self.put("\u{a0}")?,
            b'_' => self.put("-")?,
            _ => {}
        }
        Ok(())
    }

    /// Sends decoded text to the current destination.
    fn put(&mut self, text: &str) -> Result<(), ExtractError> {
        let hidden = self.state.character.hidden;
        match self.state.destination {
            Destination::Text if !hidden => return self.paragraph_text(text),
            Destination::Label if !hidden => {
                let label = self.current().paragraph.label.get_or_insert_default();
                if label.len() < MAX_LABEL {
                    label.push_str(text);
                }
            }
            Destination::Font | Destination::FontTable => {
                for (index, part) in text.split(';').enumerate() {
                    if index > 0 {
                        self.commit_font();
                    }
                    push_limited(&mut self.entry.name, part, MAX_NAME);
                }
            }
            Destination::Style if !self.entry.name.ends_with(';') => {
                let name = text.split_inclusive(';').next().unwrap_or_default();
                push_limited(&mut self.entry.name, name, MAX_NAME);
                if name.ends_with(';') {
                    let state = self.state;
                    self.commit_style(&state);
                }
            }
            Destination::Instruction => {
                if let Some(field) = self.fields.last_mut() {
                    field.instruction.push(text);
                }
            }
            Destination::PropertyName => push_limited(&mut self.property.0, text, MAX_NAME),
            Destination::PropertyValue => push_limited(&mut self.property.1, text, MAX_PROPERTY),
            _ => {}
        }
        Ok(())
    }

    fn paragraph_text(&mut self, text: &str) -> Result<(), ExtractError> {
        self.text_bytes += text.len();
        if self.text_bytes > MAX_TEXT {
            return Err(ExtractError::TooLarge);
        }
        let character = self.state.character;
        let filtered;
        let mut text = text;
        if text.bytes().any(|byte| byte < b' ' && byte != b'\t') {
            filtered = text.replace(|ch: char| ch.is_control() && ch != '\t', "");
            text = &filtered;
        }
        let upper;
        if character.caps {
            upper = text.to_uppercase();
            text = &upper;
        }
        if character.underline && text.trim().is_empty() && (text.contains('\t') || text.len() >= 3)
        {
            text = "____";
        }
        let paragraph = &mut self.current().paragraph;
        paragraph.text.text(text, character.emphasis);
        paragraph.plain.push_str(text);
        *paragraph.sizes.entry(character.size).or_default() += text.len();
        Ok(())
    }

    fn commit_font(&mut self) {
        let name = std::mem::take(&mut self.entry.name);
        if let Some(index) = self.entry.font.take() {
            let font = Font::new(
                &name,
                self.entry.charset,
                self.entry.code_page,
                self.default_page(),
            );
            self.fonts.insert(index, font);
        }
    }

    fn commit_style(&mut self, closing: &State) {
        if !self.entry.paragraph_style {
            return;
        }
        let name = self.entry.name.trim_end_matches(';').to_ascii_lowercase();
        let aliases = || name.split(',').map(str::trim);
        let named = aliases().find_map(|alias| {
            alias
                .strip_prefix("heading ")
                .and_then(|level| level.parse::<u8>().ok())
                .filter(|level| (1..=9).contains(level))
        });
        let title = aliases().any(|alias| alias == "title");
        let heading = closing
            .paragraph
            .outline
            .filter(|outline| *outline < 9)
            .map(|outline| outline + 1)
            .or(named);
        self.styles.insert(
            closing.paragraph.style,
            Style {
                heading: if title { Some(0) } else { heading },
                list: closing.paragraph.list,
                level: closing.paragraph.level,
            },
        );
    }

    fn word(&mut self, name: &[u8], parameter: Option<i32>) -> Result<(), ExtractError> {
        let starred = std::mem::take(&mut self.starred);
        if self.destination(name)? {
            return Ok(());
        }
        if starred && self.stack.len() > 1 {
            return self.skip();
        }
        if self.format(name, parameter) {
            return Ok(());
        }
        self.special(name, parameter)
    }

    /// Handles a word that starts a destination, returning whether it was one.
    fn destination(&mut self, name: &[u8]) -> Result<bool, ExtractError> {
        let current = self.state.destination;
        let root = self.stack.len() <= 1;
        let next = match name {
            b"fonttbl" => Destination::FontTable,
            b"stylesheet" => Destination::Stylesheet,
            b"listtable" => Destination::ListTable,
            b"listoverridetable" => Destination::Overrides,
            b"list" if current == Destination::ListTable => {
                self.entry.levels.clear();
                self.entry.list = 0;
                self.state.end = End::List;
                Destination::List
            }
            b"listlevel" if current == Destination::List => {
                self.entry.format = 0;
                self.state.end = End::ListLevel;
                Destination::ListLevel
            }
            b"listoverride" if current == Destination::Overrides => {
                self.entry.override_list = 0;
                self.state.end = End::Override;
                Destination::Override
            }
            b"cs" | b"ts" | b"ds" if current == Destination::Style => {
                self.entry.paragraph_style = false;
                return Ok(true);
            }
            b"listtext" | b"pntext" if current == Destination::Text => Destination::Label,
            b"field" => {
                let start = self.current().paragraph.plain.len();
                self.fields.push(Field {
                    instruction: Instruction::default(),
                    parent: current,
                    start,
                    link: false,
                });
                self.state.end = End::Field;
                return Ok(true);
            }
            b"fldinst" if !self.fields.is_empty() => Destination::Instruction,
            b"fldrslt" => match self.fields.last() {
                Some(field) => {
                    let parent = field.parent;
                    self.field_result(parent);
                    parent
                }
                None => return Ok(true),
            },
            b"formfield" | b"picprop" | b"shpinst" => Destination::Ignore,
            b"pict" => {
                self.push_media(false);
                self.state.end = End::Picture;
                Destination::Ignore
            }
            b"shp" | b"shpgrp" => {
                self.push_media(true);
                self.state.end = End::Shape;
                Destination::Ignore
            }
            b"sp" => {
                self.property.0.clear();
                self.property.1.clear();
                self.state.end = End::Property;
                Destination::Property
            }
            b"sn" => Destination::PropertyName,
            b"sv" => Destination::PropertyValue,
            b"shptxt" if self.media.last().is_some_and(|media| media.visible) => {
                self.nested.push(Context {
                    kind: Kind::TextBox,
                    ..Context::default()
                });
                self.state.end = End::TextBox;
                self.state.paragraph = ParagraphFormat::default();
                Destination::Text
            }
            b"footnote" if current == Destination::Text && !root => {
                self.nested.push(Context {
                    kind: Kind::Footnote,
                    ..Context::default()
                });
                self.state.end = End::Note;
                self.state.paragraph = ParagraphFormat::default();
                Destination::Text
            }
            b"pn" if current == Destination::Text && !root => {
                self.legacy = None;
                self.state.end = End::Legacy;
                Destination::Ignore
            }
            b"nesttableprops" => {
                self.state.nested_row = true;
                return Ok(true);
            }
            b"upr" => {
                self.unicode_destination = Some(current);
                Destination::Ignore
            }
            b"ud" => match self.unicode_destination.take() {
                Some(destination) => destination,
                None => return Ok(true),
            },
            b"shppict" | b"object" | b"result" => return Ok(true),
            b"fldinst" | b"listtext" | b"pntext" | b"footnote" | b"shptxt" => {
                if !root {
                    self.skip()?;
                }
                return Ok(true);
            }
            _ => return Ok(false),
        };
        if !root {
            self.state.destination = next;
        }
        Ok(true)
    }

    fn push_media(&mut self, shape: bool) {
        let grouped = self
            .media
            .last()
            .is_some_and(|parent| parent.shape && parent.visible);
        let visible = (grouped || self.state.destination == Destination::Text)
            && !self.state.character.hidden;
        self.media.push(Media {
            alt: String::new(),
            shape,
            picture: false,
            visible,
        });
    }

    /// Applies character and paragraph formatting, returning whether `name` was formatting.
    fn format(&mut self, name: &[u8], parameter: Option<i32>) -> bool {
        let on = parameter != Some(0);
        let number = parameter.unwrap_or(0);
        let small = |limit: u8| u8::try_from(number.clamp(0, i32::from(limit))).unwrap_or(0);
        let character = &mut self.state.character;
        let paragraph = &mut self.state.paragraph;
        match name {
            b"b" => character.emphasis.bold = on,
            b"i" => character.emphasis.italic = on,
            b"strike" | b"striked" => character.emphasis.strike = on,
            b"v" | b"deleted" => character.hidden = on,
            b"caps" => character.caps = on,
            b"ul" | b"uld" | b"uldb" | b"uldash" | b"ulth" | b"ulw" => character.underline = on,
            b"ulnone" => character.underline = false,
            b"fs" => {
                character.size = parameter
                    .and_then(|size| u16::try_from(size).ok())
                    .unwrap_or(DEFAULT_SIZE);
            }
            b"plain" => {
                *character = Character {
                    font: self.default_font,
                    ..Character::default()
                };
            }
            b"uc" => self.state.unicode_skip = small(16),
            b"pard" => *paragraph = ParagraphFormat::default(),
            b"s" => paragraph.style = number,
            b"outlinelevel" => paragraph.outline = Some(small(9)),
            b"ls" => paragraph.list = number,
            b"ilvl" => paragraph.level = small(8),
            b"intbl" => paragraph.depth = paragraph.depth.max(1),
            b"itap" => paragraph.depth = small(64),
            b"pagebb" => paragraph.break_before = on,
            b"li" | b"lin" => paragraph.indent = number,
            _ => return false,
        }
        true
    }

    fn row_definition(&mut self) -> &mut RowDefinition {
        if self.rows.len() <= self.defining {
            self.rows
                .resize_with(self.defining + 1, RowDefinition::default);
        }
        &mut self.rows[self.defining]
    }

    /// Handles text, structure and table words.
    fn special(&mut self, name: &[u8], parameter: Option<i32>) -> Result<(), ExtractError> {
        let number = parameter.unwrap_or(0);
        let destination = self.state.destination;
        let body = destination == Destination::Text;
        let depth = usize::from(self.state.paragraph.depth);
        match name {
            b"trowd" => {
                let level = if self.state.nested_row {
                    depth.max(2)
                } else {
                    1
                };
                self.defining = level - 1;
                if self.rows.len() < level {
                    self.rows.resize_with(level, RowDefinition::default);
                }
                self.rows[self.defining] = RowDefinition::default();
            }
            b"trleft" => self.row_definition().left = number,
            b"clmrg" | b"clvmrg" => self.row_definition().next = Merge::Continue,
            b"cellx" => self.row_definition().cell(number),
            b"cell" if body => self.end_cell(1)?,
            b"nestcell" if body => self.end_cell(depth.max(2))?,
            b"row" if body => self.end_row(1)?,
            b"nestrow" if body => self.end_row(depth.max(2))?,
            b"par" if body => self.end_paragraph(self.state.paragraph)?,
            b"sect" if body && self.nested.is_empty() => {
                self.end_paragraph(self.state.paragraph)?;
                self.section = Some(true);
            }
            b"sectd" | b"sbkpage" | b"sbkodd" | b"sbkeven" => {
                if let Some(breaks) = &mut self.section {
                    *breaks = true;
                }
            }
            b"sbknone" | b"sbkcol" => {
                if let Some(breaks) = &mut self.section {
                    *breaks = false;
                }
            }
            b"page" if body => self.page_break()?,
            b"line" if body => {
                if !self.state.character.hidden {
                    let paragraph = &mut self.current().paragraph;
                    paragraph.text.line_break();
                    paragraph.plain.push(' ');
                }
            }
            b"tab" => self.put("\t")?,
            b"emdash" => self.put("—")?,
            b"endash" => self.put("–")?,
            b"bullet" => self.put("•")?,
            b"lquote" => self.put("‘")?,
            b"rquote" => self.put("’")?,
            b"ldblquote" => self.put("“")?,
            b"rdblquote" => self.put("”")?,
            b"emspace" | b"enspace" | b"qmspace" | b"column" => self.put(" ")?,
            b"ansicpg" => {
                self.code_page = number;
            }
            b"mac" => self.code_page = 10000,
            b"deff" => {
                self.default_font = number;
                self.state.character.font = number;
            }
            b"f" if matches!(destination, Destination::Font | Destination::FontTable) => {
                self.entry.font = Some(number);
                self.entry.name.clear();
                self.entry.charset = None;
                self.entry.code_page = None;
            }
            b"f" => self.state.character.font = number,
            b"fcharset" => self.entry.charset = Some(number),
            b"cpg" => self.entry.code_page = Some(number),
            b"levelnfc" | b"levelnfcn" if destination == Destination::ListLevel => {
                self.entry.format = number;
            }
            b"listid" if destination == Destination::List => self.entry.list = number,
            b"listid" if destination == Destination::Override => {
                self.entry.override_list = number;
            }
            b"pnlvlblt" | b"pnlvlbody" | b"pnlvl" => {
                self.legacy = Some(Legacy {
                    ordered: name != b"pnlvlblt",
                    level: u8::try_from(number.saturating_sub(1).clamp(0, 8)).unwrap_or(0),
                });
            }
            b"ftnalt" => {
                if let Some(context) = self.nested.last_mut()
                    && context.kind == Kind::Footnote
                {
                    context.kind = Kind::Endnote;
                }
            }
            b"fftype" | b"ffres" | b"ffdefres" => {
                if let Some(field) = self.fields.last_mut() {
                    field.instruction.form(name, number);
                }
            }
            _ if self.stack.len() > 1 && self.skipped.contains(name) => {
                self.skip()?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Destinations whose content is never document text.
const SKIPPED: &str = "colortbl info header headerl headerr headerf footer footerl footerr footerf xe tc tcn \
    rxe txe pntxta pntxtb nonesttables nonshppict shprslt leveltext levelnumbers listname \
    objdata objclass annotation atnid atnauthor bkmkstart bkmkend ftnsep ftnsepc ftncn \
    aftnsep aftnsepc aftncn do template revtbl rsidtbl generator themedata \
    colorschememapping datastore latentstyles xmlnstbl mmathPr fchars lchars userprops \
    docvar private falt panose listpicture pgdsctbl background datafield fldtype";

fn push_limited(target: &mut String, text: &str, limit: usize) {
    if target.len() < limit {
        target.push_str(text);
    }
}
