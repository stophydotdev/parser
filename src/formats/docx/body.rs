mod paragraph;
mod run;
mod table;

use std::collections::{BTreeMap, HashMap};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use self::table::flatten;
use super::fields::is_page_label;
use super::links;
use super::numbering::{Counters, NumberFormat, Numbering};
use super::pages::{Mark, paginate, promote};
use super::styles::{RunProperties, Section, Styles, read_section};
use super::xml::{Source, XmlReader, next, skip};
use crate::ExtractError;
use crate::formats::ooxml::{Relationships, attr};
use crate::model::Block;
use crate::render::{self, Emphasis, Inline};

/// The deepest nesting of tables and text boxes the parser follows.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy)]
pub(super) struct Part<'a> {
    pub styles: &'a Styles,
    pub numbering: &'a Numbering,
    pub relationships: &'a Relationships,
}

/// Footnotes or endnotes, labelled in the order the document first cites them.
#[derive(Debug, Default)]
pub(super) struct NoteSet {
    texts: HashMap<String, String>,
    format: NumberFormat,
    labels: HashMap<String, String>,
    count: u32,
}

impl NoteSet {
    pub(super) fn new(texts: HashMap<String, String>, format: NumberFormat) -> Self {
        Self {
            texts,
            format,
            ..Self::default()
        }
    }

    /// Returns the note's label, and its definition the first time the note is cited.
    fn cite(&mut self, id: &str) -> Option<(String, Option<Block>)> {
        if let Some(label) = self.labels.get(id) {
            return Some((label.clone(), None));
        }
        let text = self.texts.get(id)?;
        self.count += 1;
        let mut label = self.format.format(self.count);
        if label.is_empty() {
            label = self.count.to_string();
        }
        self.labels.insert(id.to_owned(), label.clone());
        let definition = Block::Paragraph(format!("[^{label}]: {text}"));
        Some((label, Some(definition)))
    }
}

#[derive(Debug, Default)]
pub(super) struct Notes {
    pub footnotes: NoteSet,
    pub endnotes: NoteSet,
}

/// Parses the main document into pages, and returns the layout of its first section.
pub(super) fn document(
    xml: &str,
    part: Part<'_>,
    notes: Notes,
) -> Result<(Vec<Vec<Block>>, Section), ExtractError> {
    let mut parser = Parser::new(xml, part, Some(notes));
    loop {
        match parser.next()? {
            Event::Start(element) if element.local_name().as_ref() == "body" => break,
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
    let mut out = Stream::top();
    parser.content(&mut out, "body")?;
    out.marks.extend(parser.deferred.drain(..).map(Mark::Note));
    promote(&mut out.marks, &parser.sizes, &parser.heading_sizes);
    links::resolve_all(&mut out.marks, &mut parser.endnotes, &parser.bookmarks);
    let pages = paginate(out.marks, &parser.sections, parser.endnotes, parser.title);
    Ok((pages, parser.first_section.unwrap_or_default()))
}

/// Parses a header or footer part into paragraphs, leaving out page numbers. Its headings
/// and layout tables are page furniture, not document structure.
pub(super) fn running(xml: &str, part: Part<'_>) -> Result<Vec<Block>, ExtractError> {
    let mut parser = Parser::new(xml, part, None);
    let mut out = Stream::nested();
    loop {
        match parser.next()? {
            Event::Start(element) if matches!(element.local_name().as_ref(), "hdr" | "ftr") => {
                parser.content(&mut out, element.local_name().as_ref())?;
                break;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for block in paginate(out.marks, &[], Vec::new(), false)
        .into_iter()
        .flatten()
    {
        match block {
            Block::Heading { text, .. } | Block::Paragraph(text) => texts.push(text),
            Block::Table(rows) => texts.extend(rows.into_iter().flatten()),
            block => texts.push(flatten(vec![Mark::Block(block)])),
        }
    }
    Ok(texts
        .into_iter()
        .map(|text| text.replace("Page of ", "").replace("PAGE OF ", ""))
        .filter(|text| !is_page_label(text))
        .map(Block::Paragraph)
        .collect())
}

/// Parses a footnotes or endnotes part into each note's inline Markdown, by note id.
pub(super) fn notes(xml: &str, part: Part<'_>) -> Result<HashMap<String, String>, ExtractError> {
    let mut parser = Parser::new(xml, part, None);
    let mut notes = HashMap::new();
    loop {
        match parser.next()? {
            Event::Start(element)
                if matches!(element.local_name().as_ref(), "footnote" | "endnote") =>
            {
                let mut out = Stream::nested();
                parser.content(&mut out, element.local_name().as_ref())?;
                let separator = attr(&element, "type").is_some_and(|kind| kind != "normal");
                if let Some(id) = attr(&element, "id").filter(|_| !separator) {
                    notes.insert(id.into_owned(), note(out.marks));
                }
            }
            Event::Eof => return Ok(notes),
            _ => {}
        }
    }
}

/// Content in reading order. Only the document body's top-level stream breaks pages.
#[derive(Debug)]
struct Stream {
    marks: Vec<Mark>,
    top: bool,
}

impl Stream {
    fn top() -> Self {
        Self {
            marks: Vec::new(),
            top: true,
        }
    }

    fn nested() -> Self {
        Self {
            marks: Vec::new(),
            top: false,
        }
    }

    fn page_has_content(&self) -> bool {
        self.marks
            .last()
            .is_some_and(|mark| !matches!(mark, Mark::PageBreak | Mark::SectionEnd(_)))
    }
}

#[derive(Debug)]
enum Kind {
    Heading { level: u8, label: Option<String> },
    Item { depth: u8, label: Option<String> },
    Body,
}

/// A field or hyperlink, from its instruction to the end of its result.
#[derive(Debug)]
enum Field {
    /// The instruction of a complex field, read until its result starts.
    Instruction(String),
    Shown,
    /// The result is a link, which closes with the field.
    Linked,
    /// The result is a page number, which the Markdown has no pages for.
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Merge {
    #[default]
    None,
    Continue,
}

#[derive(Clone, Copy, Debug)]
struct CellProperties {
    span: usize,
    merge: Merge,
}

impl Default for CellProperties {
    fn default() -> Self {
        Self {
            span: 1,
            merge: Merge::None,
        }
    }
}

#[derive(Debug, Default)]
struct Row {
    cells: Vec<(CellProperties, Vec<Mark>)>,
    before: usize,
    after: usize,
}

struct Paragraph {
    kind: Kind,
    text: Inline,
    plain: String,
    size: u16,
    raw: bool,
    in_field: bool,
    base: RunProperties,
    run: RunProperties,
    spans: Vec<Field>,
    alternates: Vec<bool>,
    floating: Stream,
    bookmarks: Vec<String>,
}

impl Paragraph {
    /// The run's emphasis; headings are bold already, so only their italics and strikes show.
    fn emphasis(&self) -> Emphasis {
        let emphasis = self.run.emphasis();
        match self.kind {
            Kind::Heading { .. } => Emphasis {
                bold: false,
                ..emphasis
            },
            _ => emphasis,
        }
    }

    fn push(&mut self, text: &str) {
        let emphasis = self.emphasis();
        let upper;
        let text = if self.run.caps() {
            upper = text.to_uppercase();
            &upper
        } else {
            text
        };
        self.text.text(text, emphasis);
        self.plain.push_str(text);
        self.size = self.size.max(self.run.size());
    }
}

struct Parser<'x, 'a> {
    reader: XmlReader<'x>,
    part: Part<'a>,
    counters: Counters<'a>,
    notes: Option<Notes>,
    fields: Vec<Field>,
    instructions: usize,
    depth: usize,
    cells: usize,
    target_bytes: usize,
    /// Characters of visible text per font size, to find the body text size.
    sizes: HashMap<u16, usize>,
    /// The font size of the first heading at each level.
    heading_sizes: BTreeMap<u8, u16>,
    deferred: Vec<Block>,
    endnotes: Vec<Block>,
    sections: Vec<bool>,
    first_section: Option<Section>,
    title: bool,
    /// The index in the top stream of the heading each bookmark sits in.
    bookmarks: HashMap<String, usize>,
}

impl<'x> Source<'x> for Parser<'x, '_> {
    fn reader(&mut self) -> &mut XmlReader<'x> {
        &mut self.reader
    }
}

impl<'x, 'a> Parser<'x, 'a> {
    fn new(xml: &'x str, part: Part<'a>, notes: Option<Notes>) -> Self {
        Self {
            reader: Reader::from_str(xml),
            part,
            counters: Counters::new(part.numbering),
            notes,
            fields: Vec::new(),
            instructions: 0,
            depth: 0,
            cells: 0,
            target_bytes: 0,
            sizes: HashMap::new(),
            heading_sizes: BTreeMap::new(),
            deferred: Vec::new(),
            endnotes: Vec::new(),
            sections: Vec::new(),
            first_section: None,
            title: false,
            bookmarks: HashMap::new(),
        }
    }

    fn next(&mut self) -> Result<Event<'x>, ExtractError> {
        next(&mut self.reader)
    }

    fn skip(&mut self, start: &BytesStart<'_>) -> Result<(), ExtractError> {
        skip(&mut self.reader, start)
    }

    fn section(&mut self, section: Section) {
        self.sections.push(section.new_page);
        self.first_section.get_or_insert(section);
    }

    fn enter(&mut self) -> Result<(), ExtractError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(ExtractError::TooLarge);
        }
        Ok(())
    }

    fn emit(&mut self, out: &mut Stream, mark: Mark) {
        out.marks.push(mark);
        if out.top {
            out.marks.extend(self.deferred.drain(..).map(Mark::Note));
        }
    }

    fn page_break(&mut self, out: &mut Stream) {
        if out.top {
            out.marks.extend(self.deferred.drain(..).map(Mark::Note));
            out.marks.push(Mark::PageBreak);
        }
    }

    /// Reads block content until the end tag named `end`, returning any cell properties.
    fn content(&mut self, out: &mut Stream, end: &str) -> Result<CellProperties, ExtractError> {
        let mut cell = CellProperties::default();
        let mut alternates = Vec::new();
        loop {
            match self.next()? {
                Event::Start(element) => match element.local_name().as_ref() {
                    "p" => self.paragraph(out)?,
                    "tbl" => self.table(out)?,
                    "tcPr" => cell = self.cell_properties()?,
                    "sectPr" => {
                        let section = read_section(&mut self.reader)?;
                        self.section(section);
                    }
                    "AlternateContent" | "Choice" | "Fallback" => {
                        self.alternate(&mut alternates, &element)?;
                    }
                    "sdtPr" | "sdtEndPr" | "del" | "moveFrom" | "customXmlPr" => {
                        self.skip(&element)?
                    }
                    _ => {}
                },
                Event::Empty(element) if element.local_name().as_ref() == "sectPr" => {
                    self.section(Section {
                        new_page: true,
                        ..Section::default()
                    });
                }
                Event::End(element) => match element.local_name().as_ref() {
                    name if name == end => return Ok(cell),
                    "AlternateContent" => drop(alternates.pop()),
                    _ => {}
                },
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
    }

    /// Reads the first branch of markup-compatibility alternatives and skips the others.
    fn alternate(
        &mut self,
        taken: &mut Vec<bool>,
        element: &BytesStart<'_>,
    ) -> Result<(), ExtractError> {
        match taken.last_mut() {
            _ if element.local_name().as_ref() == "AlternateContent" => taken.push(false),
            Some(true) => self.skip(element)?,
            Some(branch) => *branch = true,
            None => {}
        }
        Ok(())
    }

    fn nested(&mut self, out: &mut Stream, end: &str) -> Result<(), ExtractError> {
        self.enter()?;
        self.content(out, end)?;
        self.depth -= 1;
        Ok(())
    }
}

/// Renders a note's content as the body of a Markdown footnote, which indents the blocks
/// after its first.
fn note(marks: Vec<Mark>) -> String {
    let blocks: Vec<Block> = paginate(marks, &[], Vec::new(), false)
        .into_iter()
        .flatten()
        .map(|block| match block {
            Block::Heading { text, .. } => Block::Paragraph(text),
            block => block,
        })
        .collect();
    let mut markdown = String::new();
    for (index, line) in render::markdown(&blocks).lines().enumerate() {
        if index > 0 {
            markdown.push('\n');
            if !line.is_empty() {
                markdown.push_str("    ");
            }
        }
        markdown.push_str(line);
    }
    markdown
}
