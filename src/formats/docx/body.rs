use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::fields::{hyperlink_target, is_page_label, is_page_number, is_safe_url};
use super::numbering::{Counters, Marker, NumberFormat, Numbering};
use super::pages::{Mark, paginate, promote};
use super::styles::{
    ParagraphProperties, RunProperties, Section, Style, Styles, read_paragraph_properties,
    read_run_properties, read_section,
};
use super::xml::{XmlReader, is_on, next, number, read_text, skip};
use super::{links, math};
use crate::ExtractError;
use crate::formats::ooxml::{Relationships, attr};
use crate::model::{Block, ListItem};
use crate::render::{self, Emphasis, Inline};

/// The deepest nesting of tables and text boxes the parser follows.
const MAX_DEPTH: usize = 32;
/// The most table cells, after expanding merged cells, across one document.
const MAX_TABLE_CELLS: usize = 1 << 22;
/// Word tables have at most 63 columns, so wider spans are corrupt.
const MAX_SPAN: usize = 63;
/// The most relationship target text, such as link URLs, copied into one document's output.
const MAX_TARGET_BYTES: usize = 32 << 20;
const MAX_INSTRUCTION: usize = 4096;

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

#[derive(Debug, Default)]
struct Field {
    instruction: String,
    result: bool,
    link: bool,
    /// The result is a page number, which the Markdown has no pages for.
    hidden: bool,
}

/// What closes when a hyperlink or simple field ends.
#[derive(Clone, Copy, Debug)]
enum Span {
    Plain,
    Link,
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
    spans: Vec<Span>,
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
                    "AlternateContent" => alternates.push(false),
                    "Choice" | "Fallback" => {
                        if !take_alternate(&mut alternates) {
                            self.skip(&element)?;
                        }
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

    fn paragraph(&mut self, out: &mut Stream) -> Result<(), ExtractError> {
        let mut properties = ParagraphProperties::default();
        let mut event = self.next()?;
        while matches!(event, Event::Text(_) | Event::Comment(_)) {
            event = self.next()?;
        }
        if let Event::Start(element) | Event::Empty(element) = &event
            && element.local_name().as_ref() == "pPr"
        {
            if matches!(event, Event::Start(_)) {
                read_paragraph_properties(&mut self.reader, &mut properties)?;
            }
            event = self.next()?;
        }
        let styles = self.part.styles;
        let style = styles.paragraph(properties.style.as_deref());
        let base = style
            .map_or_else(RunProperties::default, |style| style.run)
            .or(styles.defaults());
        let mut paragraph = Paragraph {
            kind: self.classify(&properties, style, out),
            text: Inline::default(),
            plain: String::new(),
            size: 0,
            raw: false,
            in_field: !self.fields.is_empty(),
            base,
            run: base,
            spans: Vec::new(),
            alternates: Vec::new(),
            floating: Stream::nested(),
            bookmarks: Vec::new(),
        };
        loop {
            match event {
                Event::Start(element) => self.paragraph_start(out, &mut paragraph, &element)?,
                Event::Empty(element) => self.paragraph_empty(out, &mut paragraph, &element),
                Event::End(element) => match element.local_name().as_ref() {
                    "p" => break,
                    "hyperlink" | "fldSimple" => match paragraph.spans.pop() {
                        Some(Span::Link) => paragraph.text.end_link(),
                        Some(Span::Hidden) => self.instructions -= 1,
                        Some(Span::Plain) | None => {}
                    },
                    "AlternateContent" => drop(paragraph.alternates.pop()),
                    _ => {}
                },
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
            event = self.next()?;
        }
        self.emit_part(out, &mut paragraph);
        for mark in paragraph.floating.marks {
            self.emit(out, mark);
        }
        if let Some(section) = properties.section {
            self.section(section);
            if out.top {
                out.marks.push(Mark::SectionEnd(self.sections.len() - 1));
            }
        }
        Ok(())
    }

    fn classify(
        &mut self,
        properties: &ParagraphProperties,
        style: Option<&Style>,
        out: &mut Stream,
    ) -> Kind {
        let inherited = style.map(|style| &style.paragraph);
        let page_break_before = properties
            .page_break_before
            .or(inherited.and_then(|inherited| inherited.page_break_before));
        if page_break_before == Some(true) && out.page_has_content() {
            self.page_break(out);
        }
        let numbering = properties
            .numbering
            .or(inherited.and_then(|inherited| inherited.numbering))
            .filter(|id| *id != 0);
        let level = properties
            .level
            .or(inherited.and_then(|inherited| inherited.level))
            .unwrap_or(0);
        let marker = numbering.and_then(|id| self.counters.next(id, level));
        if let Some(depth) = style.and_then(|style| style.toc) {
            return Kind::Item { depth, label: None };
        }
        if style.is_some_and(|style| style.title) {
            self.title = true;
            return Kind::Heading {
                level: 0,
                label: None,
            };
        }
        let outline = properties
            .outline
            .or(inherited.and_then(|inherited| inherited.outline));
        if let Some(outline) = outline.filter(|outline| *outline < 9) {
            let label = match marker {
                Some(Marker::Number(label)) => Some(label),
                _ => None,
            };
            return Kind::Heading {
                level: (outline + 1).min(6),
                label,
            };
        }
        match marker {
            Some(Marker::Bullet) => Kind::Item {
                depth: level,
                label: None,
            },
            Some(Marker::Number(label)) => Kind::Item {
                depth: level,
                label: Some(label),
            },
            None => Kind::Body,
        }
    }

    /// Emits the paragraph text read so far; a page break can split one paragraph into parts.
    fn emit_part(&mut self, out: &mut Stream, paragraph: &mut Paragraph) {
        let text = std::mem::take(&mut paragraph.text).finish();
        let plain = std::mem::take(&mut paragraph.plain);
        let size = std::mem::take(&mut paragraph.size);
        let raw = std::mem::take(&mut paragraph.raw);
        if text.is_empty() {
            return;
        }
        let mark = match std::mem::replace(&mut paragraph.kind, Kind::Body) {
            Kind::Heading { level, label } => {
                self.heading_sizes.entry(level).or_insert(size);
                Mark::Block(Block::Heading {
                    level,
                    text: match label {
                        Some(label) => format!("{label} {text}"),
                        None => text,
                    },
                })
            }
            Kind::Item { depth, label } => Mark::Item(ListItem {
                depth,
                ordered: label.is_some(),
                label,
                text,
            }),
            Kind::Body
                if out.top
                    && !raw
                    && !paragraph.in_field
                    && self.fields.is_empty()
                    && is_heading_like(&plain) =>
            {
                let mut heading = Inline::default();
                heading.text(&plain, Emphasis::default());
                Mark::Candidate {
                    size,
                    heading: heading.finish(),
                    paragraph: text,
                }
            }
            Kind::Body => Mark::Block(Block::Paragraph(text)),
        };
        let bookmarks = std::mem::take(&mut paragraph.bookmarks);
        if out.top
            && matches!(
                mark,
                Mark::Block(Block::Heading { .. }) | Mark::Candidate { .. }
            )
        {
            let index = out.marks.len();
            self.bookmarks
                .extend(bookmarks.into_iter().map(|name| (name, index)));
        }
        self.emit(out, mark);
    }

    fn paragraph_start(
        &mut self,
        out: &mut Stream,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
    ) -> Result<(), ExtractError> {
        match element.local_name().as_ref() {
            "r" => paragraph.run = paragraph.base,
            "rPr" => {
                let mut direct = RunProperties::default();
                let style = read_run_properties(&mut self.reader, &mut direct)?;
                let character = style
                    .and_then(|style| self.part.styles.get(&style))
                    .map_or_else(RunProperties::default, |style| style.run);
                paragraph.run = direct.or(character).or(paragraph.base);
            }
            "t" => {
                let text = read_text(&mut self.reader)?;
                if self.visible(paragraph) {
                    if out.top && matches!(paragraph.kind, Kind::Body) {
                        *self.sizes.entry(paragraph.run.size()).or_default() += text.len();
                    }
                    paragraph.push(&text);
                }
            }
            "instrText" => {
                let text = read_text(&mut self.reader)?;
                if let Some(field) = self.fields.last_mut()
                    && !field.result
                    && field.instruction.len() < MAX_INSTRUCTION
                {
                    field.instruction.push_str(&text);
                }
            }
            "hyperlink" => {
                let target = attr(element, "id")
                    .and_then(|id| self.part.relationships.external(&id).map(str::to_owned))
                    .or_else(|| attr(element, "anchor").map(|name| links::internal(&name)));
                self.copy_target(target.as_deref())?;
                let span = self.link_span(paragraph, target.as_deref());
                paragraph.spans.push(span);
            }
            "fldSimple" => {
                let instruction = attr(element, "instr").unwrap_or_default();
                let span = if is_page_number(&instruction) {
                    self.instructions += 1;
                    Span::Hidden
                } else {
                    self.link_span(paragraph, hyperlink_target(&instruction).as_deref())
                };
                paragraph.spans.push(span);
            }
            "fldChar" => {
                let checkbox = self.form_checkbox()?;
                self.field_char(paragraph, element, checkbox);
            }
            "drawing" => self.drawing(paragraph)?,
            name @ ("oMathPara" | "oMath") => {
                let delimiter = if name == "oMathPara" { "$$" } else { "$" };
                let latex = math::latex(&mut self.reader, name)?;
                if self.visible(paragraph) && !latex.is_empty() {
                    paragraph
                        .text
                        .raw(&format!("{delimiter}{latex}{delimiter}"));
                    paragraph.raw = true;
                }
            }
            "pict" | "object" => self.vml(paragraph, element.local_name().as_ref())?,
            "AlternateContent" => paragraph.alternates.push(false),
            "Choice" | "Fallback" => {
                if !take_alternate(&mut paragraph.alternates) {
                    self.skip(element)?;
                }
            }
            "pPr" | "del" | "moveFrom" | "delText" | "delInstrText" | "sdtPr" | "sdtEndPr"
            | "customXmlPr" | "rPrChange" => self.skip(element)?,
            _ => self.paragraph_empty(out, paragraph, element),
        }
        Ok(())
    }

    fn paragraph_empty(
        &mut self,
        out: &mut Stream,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
    ) {
        let name = element.local_name();
        match name.as_ref() {
            "fldChar" => return self.field_char(paragraph, element, None),
            "bookmarkStart" => {
                paragraph.bookmarks.extend(
                    attr(element, "name")
                        .filter(|name| name != "_GoBack")
                        .map(Cow::into_owned),
                );
                return;
            }
            _ => {}
        }
        if !self.visible(paragraph) {
            return;
        }
        match name.as_ref() {
            "r" => paragraph.run = paragraph.base,
            "tab" | "ptab" => paragraph.push(" "),
            "br" => match attr(element, "type").as_deref() {
                Some("page") if out.top => {
                    self.emit_part(out, paragraph);
                    self.page_break(out);
                }
                Some("page" | "column") => paragraph.push(" "),
                _ => paragraph.text.line_break(),
            },
            "cr" => paragraph.text.line_break(),
            "noBreakHyphen" => paragraph.push("-"),
            "sym" => {
                let code =
                    attr(element, "char").and_then(|code| u32::from_str_radix(&code, 16).ok());
                let font = attr(element, "font").unwrap_or_default();
                if let Some(ch) = code.and_then(|code| symbol(&font, code)) {
                    paragraph.push(ch.encode_utf8(&mut [0; 4]));
                }
            }
            "footnoteReference" => self.cite(paragraph, element, false),
            "endnoteReference" => self.cite(paragraph, element, true),
            _ => {}
        }
    }

    fn visible(&self, paragraph: &Paragraph) -> bool {
        self.instructions == 0 && !paragraph.run.hidden()
    }

    fn link_span(&self, paragraph: &mut Paragraph, target: Option<&str>) -> Span {
        if self.start_link(paragraph, target) {
            Span::Link
        } else {
            Span::Plain
        }
    }

    fn start_link(&self, paragraph: &mut Paragraph, target: Option<&str>) -> bool {
        let Some(target) = target.map(str::trim).filter(|target| is_safe_url(target)) else {
            return false;
        };
        if self.instructions > 0 {
            return false;
        }
        paragraph.text.start_link(target);
        paragraph.raw = true;
        true
    }

    fn cite(&mut self, paragraph: &mut Paragraph, element: &BytesStart<'_>, endnote: bool) {
        let (Some(notes), Some(id)) = (&mut self.notes, attr(element, "id")) else {
            return;
        };
        let set = if endnote {
            &mut notes.endnotes
        } else {
            &mut notes.footnotes
        };
        let Some((label, definition)) = set.cite(&id) else {
            return;
        };
        paragraph.text.raw(&format!("[^{label}]"));
        paragraph.raw = true;
        if let Some(definition) = definition {
            if endnote {
                self.endnotes.push(definition);
            } else {
                self.deferred.push(definition);
            }
        }
    }

    fn field_char(
        &mut self,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
        checkbox: Option<bool>,
    ) {
        match attr(element, "fldCharType").as_deref() {
            Some("begin") => {
                if let Some(checked) = checkbox
                    && self.visible(paragraph)
                {
                    paragraph.push(if checked { "☒" } else { "☐" });
                }
                self.fields.push(Field::default());
                self.instructions += 1;
            }
            Some("separate") => {
                let Some(field) = self.fields.last_mut().filter(|field| !field.result) else {
                    return;
                };
                field.result = true;
                if is_page_number(&field.instruction) {
                    field.hidden = true;
                    return;
                }
                self.instructions -= 1;
                let target = hyperlink_target(&field.instruction);
                if self.start_link(paragraph, target.as_deref())
                    && let Some(field) = self.fields.last_mut()
                {
                    field.link = true;
                }
            }
            Some("end") => {
                if let Some(field) = self.fields.pop() {
                    if !field.result || field.hidden {
                        self.instructions -= 1;
                    }
                    if field.link {
                        paragraph.text.end_link();
                    }
                }
            }
            _ => {}
        }
    }

    /// Reads the form field data inside a `fldChar` just opened, returning a checkbox's state.
    fn form_checkbox(&mut self) -> Result<Option<bool>, ExtractError> {
        let mut checkbox = false;
        let mut default = false;
        let mut checked = None;
        loop {
            match self.next()? {
                Event::Start(element) | Event::Empty(element) => {
                    match element.local_name().as_ref() {
                        "checkBox" => checkbox = true,
                        "default" if checkbox => default = is_on(&element),
                        "checked" => checked = Some(is_on(&element)),
                        _ => {}
                    }
                }
                Event::End(element) if element.local_name().as_ref() == "fldChar" => {
                    return Ok(checkbox.then(|| checked.unwrap_or(default)));
                }
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
    }

    fn drawing(&mut self, paragraph: &mut Paragraph) -> Result<(), ExtractError> {
        let mut description = String::new();
        let mut decorative = false;
        let mut picture = false;
        loop {
            match self.next()? {
                Event::Start(element) if element.local_name().as_ref() == "txbxContent" => {
                    self.nested(&mut paragraph.floating, "txbxContent")?;
                }
                Event::Start(element) if element.local_name().as_ref() == "Fallback" => {
                    self.skip(&element)?
                }
                Event::Start(element) | Event::Empty(element) => {
                    match element.local_name().as_ref() {
                        "docPr" => {
                            description = attr(&element, "descr")
                                .filter(|text| !text.trim().is_empty())
                                .or_else(|| attr(&element, "title"))
                                .unwrap_or_default()
                                .into_owned();
                        }
                        "decorative" => decorative = is_on(&element),
                        "blip" | "chart" | "relIds" => picture = true,
                        _ => {}
                    }
                }
                Event::End(element) if element.local_name().as_ref() == "drawing" => break,
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
        if picture && !decorative {
            self.image(paragraph, &description);
        }
        Ok(())
    }

    /// Reads legacy VML content, such as `w:pict`, through the end tag named `end`.
    fn vml(&mut self, paragraph: &mut Paragraph, end: &str) -> Result<(), ExtractError> {
        let mut description = String::new();
        let mut picture = false;
        loop {
            match self.next()? {
                Event::Start(element) if element.local_name().as_ref() == "txbxContent" => {
                    self.nested(&mut paragraph.floating, "txbxContent")?;
                }
                Event::Start(element) | Event::Empty(element) => {
                    match element.local_name().as_ref() {
                        "shape" | "rect" => {
                            if let Some(alt) =
                                attr(&element, "alt").filter(|alt| !alt.trim().is_empty())
                            {
                                description = alt.into_owned();
                            }
                        }
                        "imagedata" => {
                            if description.is_empty()
                                && let Some(title) = attr(&element, "title")
                            {
                                description = title.into_owned();
                            }
                            picture = true;
                        }
                        _ => {}
                    }
                }
                Event::End(element) if element.local_name().as_ref() == end => break,
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
        if picture {
            self.image(paragraph, &description);
        }
        Ok(())
    }

    /// Writes an image as its alternative text, since the Markdown carries no image files;
    /// images without any are left out.
    fn image(&self, paragraph: &mut Paragraph, description: &str) {
        if self.visible(paragraph) && !description.trim().is_empty() {
            for text in [" ", description, " "] {
                paragraph.text.text(text, Emphasis::default());
            }
            paragraph.raw = true;
        }
    }

    /// Charges a relationship target against the budget that stops a file from citing one
    /// long target many times to inflate its output.
    fn copy_target(&mut self, target: Option<&str>) -> Result<(), ExtractError> {
        self.target_bytes += target.map_or(0, str::len);
        if self.target_bytes > MAX_TARGET_BYTES {
            return Err(ExtractError::TooLarge);
        }
        Ok(())
    }

    fn nested(&mut self, out: &mut Stream, end: &str) -> Result<(), ExtractError> {
        self.enter()?;
        self.content(out, end)?;
        self.depth -= 1;
        Ok(())
    }

    fn cell_properties(&mut self) -> Result<CellProperties, ExtractError> {
        let mut properties = CellProperties::default();
        loop {
            match self.next()? {
                Event::Start(element) if element.local_name().as_ref() == "tcPrChange" => {
                    self.skip(&element)?
                }
                Event::Start(element) | Event::Empty(element) => {
                    match element.local_name().as_ref() {
                        "gridSpan" => {
                            properties.span = number(&element).unwrap_or(1).clamp(1, MAX_SPAN)
                        }
                        "vMerge" | "hMerge"
                            if attr(&element, "val").as_deref() != Some("restart") =>
                        {
                            properties.merge = Merge::Continue;
                        }
                        _ => {}
                    }
                }
                Event::End(element) if element.local_name().as_ref() == "tcPr" => {
                    return Ok(properties);
                }
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
    }

    fn row_properties(&mut self, row: &mut Row) -> Result<(), ExtractError> {
        loop {
            match self.next()? {
                Event::Start(element) if element.local_name().as_ref() == "trPrChange" => {
                    self.skip(&element)?
                }
                Event::Start(element) | Event::Empty(element) => {
                    match element.local_name().as_ref() {
                        "gridBefore" => row.before = number(&element).unwrap_or(0).min(MAX_SPAN),
                        "gridAfter" => row.after = number(&element).unwrap_or(0).min(MAX_SPAN),
                        _ => {}
                    }
                }
                Event::End(element) if element.local_name().as_ref() == "trPr" => return Ok(()),
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
    }

    fn table(&mut self, out: &mut Stream) -> Result<(), ExtractError> {
        self.enter()?;
        let mut rows: Vec<Row> = Vec::new();
        let mut alternates = Vec::new();
        loop {
            match self.next()? {
                Event::Start(element) => match element.local_name().as_ref() {
                    "tr" => rows.push(Row::default()),
                    "trPr" => {
                        let mut row = rows.pop().unwrap_or_default();
                        self.row_properties(&mut row)?;
                        rows.push(row);
                    }
                    "tc" => {
                        let mut cell = Stream::nested();
                        let properties = self.content(&mut cell, "tc")?;
                        if rows.is_empty() {
                            rows.push(Row::default());
                        }
                        if let Some(row) = rows.last_mut() {
                            row.cells.push((properties, cell.marks));
                        }
                    }
                    "AlternateContent" => alternates.push(false),
                    "Choice" | "Fallback" => {
                        if !take_alternate(&mut alternates) {
                            self.skip(&element)?;
                        }
                    }
                    "tblPr" | "tblGrid" | "tblPrEx" | "sdtPr" | "sdtEndPr" | "del" | "moveFrom"
                    | "customXmlPr" => self.skip(&element)?,
                    _ => {}
                },
                Event::End(element) => match element.local_name().as_ref() {
                    "tbl" => break,
                    "AlternateContent" => drop(alternates.pop()),
                    _ => {}
                },
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
        }
        self.depth -= 1;
        self.emit_table(out, rows)
    }

    fn emit_table(&mut self, out: &mut Stream, mut rows: Vec<Row>) -> Result<(), ExtractError> {
        if let [row] = rows.as_mut_slice()
            && let [(_, marks)] = row.cells.as_mut_slice()
        {
            for mark in std::mem::take(marks) {
                self.emit(out, mark);
            }
            return Ok(());
        }
        let width = rows
            .iter()
            .map(|row| {
                row.before + row.after + row.cells.iter().map(|(cell, _)| cell.span).sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        self.cells = self.cells.saturating_add(width.saturating_mul(rows.len()));
        if self.cells > MAX_TABLE_CELLS {
            return Err(ExtractError::TooLarge);
        }
        let grid: Vec<Vec<Option<String>>> = rows
            .into_iter()
            .map(|row| {
                let mut cells = vec![None; row.before];
                for (properties, marks) in row.cells {
                    cells.push(match properties.merge {
                        Merge::Continue => None,
                        Merge::None => Some(flatten(marks)),
                    });
                    cells.resize(cells.len() + properties.span - 1, None);
                }
                cells.resize(width, None);
                cells
            })
            .collect();
        let mut texts = grid
            .iter()
            .flatten()
            .flatten()
            .filter(|text| !text.is_empty());
        if let (Some(_), None) = (texts.next(), texts.next()) {
            let text = grid
                .into_iter()
                .flatten()
                .flatten()
                .find(|text| !text.is_empty());
            self.emit(out, Mark::Block(Block::Paragraph(text.unwrap_or_default())));
            return Ok(());
        }
        let grid: Vec<Vec<Option<String>>> = grid
            .into_iter()
            .filter(|row| row.iter().any(Option::is_some))
            .skip_while(|row| row.iter().flatten().all(String::is_empty))
            .collect();
        let columns: Vec<bool> = (0..width)
            .map(|column| grid.iter().any(|row| row[column].is_some()))
            .collect();
        let table: Vec<Vec<String>> = grid
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .zip(&columns)
                    .filter(|(_, kept)| **kept)
                    .map(|(cell, _)| {
                        let mut cell = cell.unwrap_or_default();
                        if cell.starts_with("\\#") || cell.starts_with("\\>") {
                            cell.remove(0);
                        }
                        cell
                    })
                    .collect()
            })
            .collect();
        if table.is_empty() {
            return Ok(());
        }
        self.emit(out, Mark::Block(Block::Table(table)));
        Ok(())
    }
}

fn take_alternate(alternates: &mut [bool]) -> bool {
    match alternates.last_mut() {
        Some(taken) if *taken => false,
        Some(taken) => {
            *taken = true;
            true
        }
        None => true,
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

/// Joins nested content into one line of inline Markdown.
fn flatten(marks: Vec<Mark>) -> String {
    let mut parts = Vec::new();
    for mark in marks {
        match mark {
            Mark::Block(
                Block::Paragraph(text) | Block::Heading { text, .. } | Block::Code { text, .. },
            ) => parts.push(text),
            Mark::Block(Block::Table(rows)) => parts.extend(rows.into_iter().map(|row| {
                row.into_iter()
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })),
            Mark::Block(Block::Grid(rows)) => parts.extend(rows.into_iter().map(|row| {
                row.into_iter()
                    .map(|cell| cell.text)
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })),
            Mark::Block(Block::Quote(blocks)) => parts.push(crate::render::markdown(&blocks)),
            Mark::Block(Block::List(items)) => {
                parts.extend(
                    items
                        .into_iter()
                        .map(|item| item_line(item.label.as_deref(), &item.text)),
                );
            }
            Mark::Item(item) => parts.push(item_line(item.label.as_deref(), &item.text)),
            Mark::Candidate { paragraph, .. } => parts.push(paragraph),
            Mark::Block(Block::Image { .. })
            | Mark::Note(_)
            | Mark::PageBreak
            | Mark::SectionEnd(_) => {}
        }
    }
    parts.join(" ").replace('\n', " ")
}

fn item_line(label: Option<&str>, text: &str) -> String {
    format!("{} {text}", label.unwrap_or("•"))
}

fn is_heading_like(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() <= 100
        && text.chars().any(char::is_alphabetic)
        && !text.starts_with(['☐', '☒', '☑'])
        && !text.ends_with(['.', ',', ';', ':', '!', '。', '，', '；', '：', '！'])
}

fn symbol(font: &str, code: u32) -> Option<char> {
    let code = if (0xF000..=0xF0FF).contains(&code) {
        code - 0xF000
    } else {
        code
    };
    let font = font.to_ascii_lowercase();
    let mapped = match (font.as_str(), code) {
        ("symbol", 0xB7) | ("wingdings", 0x9F) => '•',
        ("symbol", 0xB4) => '×',
        ("symbol", 0xB0) => '°',
        ("symbol", 0xB1) => '±',
        ("symbol", 0xA3) => '≤',
        ("symbol", 0xB3) => '≥',
        ("symbol", 0xB9) => '≠',
        ("symbol", 0xAE) => '→',
        ("symbol", 0xAC) => '←',
        ("symbol", 0xD3 | 0xE3) => '©',
        ("symbol", 0xD2 | 0xE2) => '®',
        ("symbol", 0xD4 | 0xE4) => '™',
        ("symbol", 0x61..=0x7A) => {
            return "αβχδεφγηιϕκλμνοπθρστυϖωξψζ"
                .chars()
                .nth((code - 0x61) as usize);
        }
        ("symbol", 0x41..=0x5A) => {
            return "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ"
                .chars()
                .nth((code - 0x41) as usize);
        }
        ("wingdings", 0xFC) | ("wingdings 2", 0x50) => '✓',
        ("wingdings", 0xFB) | ("wingdings 2", 0x4F) => '✗',
        ("wingdings", 0xFE) | ("wingdings 2", 0x52) => '☑',
        ("wingdings", 0xFD) | ("wingdings 2", 0x54) => '☒',
        ("wingdings", 0x6F | 0xA8) | ("wingdings 2", 0xA3) => '☐',
        ("wingdings", 0x71) => '❑',
        ("wingdings", 0x6E) => '■',
        ("wingdings", 0xA7) => '▪',
        ("wingdings", 0x76) => '❖',
        ("wingdings", 0xD8) => '➢',
        ("wingdings", 0xE0 | 0xE8) => '➔',
        ("symbol" | "wingdings" | "wingdings 2" | "wingdings 3" | "webdings", _) => return None,
        _ => return char::from_u32(code).filter(|ch| !ch.is_control()),
    };
    Some(mapped)
}
