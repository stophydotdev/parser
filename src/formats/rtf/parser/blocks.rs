use std::collections::BTreeMap;

use super::super::pages::{Mark, flatten, is_heading_like};
use super::super::table::{Table, count_cells};
use super::{Destination, Kind, Paragraph, ParagraphFormat, Parser, Style};
use crate::ExtractError;
use crate::model::ListItem;
use crate::render::{Emphasis, Inline};

const BULLET: i32 = 23;
const NO_NUMBER: i32 = 255;

impl Parser<'_> {
    pub(super) fn page_break(&mut self) -> Result<(), ExtractError> {
        if !self.nested.is_empty() || self.state.paragraph.depth > 0 {
            return Ok(());
        }
        let started = !self.body.paragraph.plain.is_empty() || self.body.paragraph.raw;
        self.end_paragraph(self.state.paragraph)?;
        self.body.paragraph.continued = started;
        self.section = None;
        let marks = &mut self.body.marks;
        marks.extend(self.footnotes_waiting.drain(..).map(Mark::Note));
        marks.push(Mark::PageBreak);
        Ok(())
    }

    pub(super) fn field_result(&mut self, parent: Destination) {
        if parent != Destination::Text || self.state.character.hidden {
            return;
        }
        let Some(target) = self
            .fields
            .last()
            .and_then(|field| field.instruction.hyperlink())
        else {
            return;
        };
        let paragraph = &mut self.current().paragraph;
        paragraph.text.start_link(&target);
        paragraph.raw = true;
        if let Some(field) = self.fields.last_mut() {
            field.link = true;
        }
    }

    pub(super) fn end_field(&mut self) -> Result<(), ExtractError> {
        let Some(field) = self.fields.pop() else {
            return Ok(());
        };
        if field.link {
            self.current().paragraph.text.end_link();
        }
        if field.parent != Destination::Text || self.state.destination != Destination::Text {
            return Ok(());
        }
        if let Some(checked) = field.instruction.checkbox() {
            return self.put(if checked { "☒" } else { "☐" });
        }
        let empty = self.current().paragraph.plain.len() == field.start;
        match field.instruction.symbol() {
            Some(symbol) if empty => self.put(symbol.encode_utf8(&mut [0; 4])),
            _ => Ok(()),
        }
    }

    pub(super) fn end_note(&mut self, format: ParagraphFormat) -> Result<(), ExtractError> {
        self.end_paragraph(ParagraphFormat { depth: 0, ..format })?;
        let Some(context) = self.nested.pop() else {
            return Ok(());
        };
        let mut marks = context.marks;
        marks.extend(context.floating);
        let text = flatten(marks);
        if text.is_empty() {
            return Ok(());
        }
        let label = if context.kind == Kind::Endnote {
            roman(self.endnotes.len() + 1)
        } else {
            self.footnotes += 1;
            self.footnotes.to_string()
        };
        let definition = format!("[^{label}]: {text}");
        if context.kind == Kind::Endnote {
            self.endnotes.push(definition);
        } else {
            self.footnotes_waiting.push(definition);
        }
        let paragraph = &mut self.current().paragraph;
        paragraph.text.raw(&format!("[^{label}]"));
        paragraph.raw = true;
        Ok(())
    }

    pub(super) fn end_text_box(&mut self, format: ParagraphFormat) -> Result<(), ExtractError> {
        self.end_paragraph(ParagraphFormat { depth: 0, ..format })?;
        if let Some(context) = self.nested.pop() {
            let floating = &mut self.current().floating;
            floating.extend(context.marks);
            floating.extend(context.floating);
        }
        Ok(())
    }

    pub(super) fn end_picture(&mut self) {
        let Some(picture) = self.media.pop() else {
            return;
        };
        match self.media.last_mut() {
            Some(shape) if shape.shape => {
                shape.picture = true;
                if shape.alt.is_empty() {
                    shape.alt = picture.alt;
                }
            }
            _ if picture.visible => self.image(&picture.alt),
            _ => {}
        }
    }

    pub(super) fn end_shape(&mut self) {
        if let Some(shape) = self.media.pop()
            && shape.picture
            && shape.visible
        {
            self.image(&shape.alt);
        }
    }

    pub(super) fn end_property(&mut self) {
        let (name, value) = &mut self.property;
        if name.trim() == "wzDescription"
            && let Some(media) = self.media.last_mut()
        {
            media.alt = std::mem::take(value);
        }
    }

    /// Writes an image as its alternative text; images without any are left out.
    pub(super) fn image(&mut self, alt: &str) {
        let alt = alt.trim();
        if !alt.is_empty() {
            let paragraph = &mut self.current().paragraph;
            paragraph.text.image(alt);
            paragraph.raw = true;
        }
    }

    pub(super) fn end_cell(&mut self, depth: usize) -> Result<(), ExtractError> {
        self.end_paragraph_in(depth)?;
        self.table(depth).end_cell();
        Ok(())
    }

    pub(super) fn end_row(&mut self, depth: usize) -> Result<(), ExtractError> {
        self.end_paragraph_in(depth)?;
        let definition = self.rows.get(depth - 1).cloned().unwrap_or_default();
        count_cells(&mut self.cells, definition.len().max(1))?;
        self.table(depth).end_row(definition);
        Ok(())
    }

    fn end_paragraph_in(&mut self, depth: usize) -> Result<(), ExtractError> {
        self.end_paragraph(ParagraphFormat {
            depth: u8::try_from(depth).unwrap_or(u8::MAX),
            ..self.state.paragraph
        })
    }

    pub(super) fn table(&mut self, depth: usize) -> &mut Table {
        let tables = &mut self.current().tables;
        if tables.len() < depth {
            tables.resize_with(depth, Table::default);
        }
        &mut tables[depth - 1]
    }

    /// Finishes tables nested deeper than `depth`, placing each in its parent.
    pub(super) fn close_tables(&mut self, depth: usize) -> Result<(), ExtractError> {
        while self.current().tables.len() > depth {
            let Some(table) = self.current().tables.pop() else {
                break;
            };
            let marks = table.finish(&mut self.cells)?;
            let parent = self.current().tables.len();
            for mark in marks {
                self.place(parent, mark);
            }
        }
        Ok(())
    }

    pub(super) fn place(&mut self, depth: usize, mark: Mark) {
        if depth > 0 {
            self.table(depth).cell.push(mark);
        } else if let Some(context) = self.nested.last_mut() {
            context.marks.push(mark);
        } else {
            let marks = &mut self.body.marks;
            if self.section.take() == Some(true)
                && marks
                    .last()
                    .is_some_and(|mark| !matches!(mark, Mark::PageBreak))
            {
                marks.push(Mark::PageBreak);
            }
            marks.push(mark);
            marks.extend(self.footnotes_waiting.drain(..).map(Mark::Note));
        }
    }

    pub(super) fn end_paragraph(&mut self, format: ParagraphFormat) -> Result<(), ExtractError> {
        let depth = usize::from(format.depth);
        self.close_tables(depth)?;
        let context = self.current();
        let paragraph = std::mem::take(&mut context.paragraph);
        let floating = std::mem::take(&mut context.floating);
        let top = self.nested.is_empty() && depth == 0;
        if top && format.break_before && !paragraph.continued {
            let marks = &mut self.body.marks;
            if marks
                .last()
                .is_some_and(|mark| !matches!(mark, Mark::PageBreak))
            {
                marks.push(Mark::PageBreak);
            }
        }
        if let Some(mark) = self.classify(paragraph, format, top) {
            self.place(depth, mark);
        }
        for mark in floating {
            self.place(depth, mark);
        }
        Ok(())
    }

    pub(super) fn classify(
        &mut self,
        paragraph: Paragraph,
        format: ParagraphFormat,
        top: bool,
    ) -> Option<Mark> {
        let text = paragraph.text.finish();
        let label = paragraph
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty());
        let style = self.styles.get(&format.style);
        if !paragraph.continued {
            let styled = style.and_then(|style| style.heading);
            let level = match styled {
                Some(0) => Some(0),
                _ => format
                    .outline
                    .filter(|outline| *outline < 9)
                    .map(|outline| outline + 1)
                    .or(styled),
            };
            if let Some(level) = level
                && reads_as_heading(&paragraph.plain)
            {
                if text.is_empty() {
                    return None;
                }
                let level = level.min(6);
                self.title |= level == 0;
                self.heading_sizes
                    .entry(level)
                    .or_insert(dominant_size(&paragraph.sizes));
                let mut heading = Inline::default();
                if let Some(label) = label.filter(|label| !is_bullet(label)) {
                    heading.text(label, Emphasis::default());
                    heading.text(" ", Emphasis::default());
                }
                heading.text(&paragraph.plain, Emphasis::default());
                let heading = heading.finish();
                return Some(Mark::Heading(
                    level,
                    if heading.is_empty() { text } else { heading },
                ));
            }
            if let Some(item) = self.list_item(format, style, label, &text) {
                return (!item.text.is_empty()).then_some(Mark::Item(item, format.indent));
            }
            if let Some(text) = typed_bullet(&text) {
                let item = ListItem {
                    depth: 0,
                    ordered: false,
                    label: None,
                    text: text.to_owned(),
                };
                return Some(Mark::Item(item, format.indent));
            }
        }
        if text.is_empty() {
            return None;
        }
        if !top {
            return Some(Mark::Paragraph(text));
        }
        for (&size, &count) in &paragraph.sizes {
            *self.sizes.entry(size).or_default() += count;
        }
        if paragraph.raw || !self.fields.is_empty() || !is_heading_like(&paragraph.plain) {
            return Some(Mark::Paragraph(text));
        }
        let mut heading = Inline::default();
        heading.text(&paragraph.plain, Emphasis::default());
        Some(Mark::Candidate {
            size: dominant_size(&paragraph.sizes),
            heading: heading.finish(),
            paragraph: text,
        })
    }

    pub(super) fn list_item(
        &self,
        format: ParagraphFormat,
        style: Option<&Style>,
        label: Option<&str>,
        text: &str,
    ) -> Option<ListItem> {
        let (list, level) = match style {
            Some(style) if format.list == 0 => (style.list, style.level.max(format.level)),
            _ => (format.list, format.level),
        };
        let number = (list > 0)
            .then(|| self.overrides.get(&list))
            .flatten()
            .and_then(|list| self.lists.get(list))
            .and_then(|levels| levels.get(usize::from(level)).copied());
        let ordered = match (number, label, format.legacy) {
            (Some(BULLET), ..) => false,
            (Some(NO_NUMBER), None, _) | (None, None, None) => return None,
            (Some(_), ..) => true,
            (None, Some(label), _) => !is_bullet(label),
            (None, None, Some(legacy)) => legacy.ordered,
        };
        let depth = match format.legacy {
            Some(legacy) if list == 0 => legacy.level,
            _ => level,
        };
        Some(ListItem {
            depth,
            ordered,
            label: label.filter(|_| ordered).map(str::to_owned),
            text: text.to_owned(),
        })
    }
}

/// The font size that most of a paragraph's text is set in, the smallest on a tie.
fn dominant_size(sizes: &BTreeMap<u16, usize>) -> u16 {
    let best = sizes.iter().fold(
        (0, 0),
        |best, (&size, &count)| {
            if count > best.1 { (size, count) } else { best }
        },
    );
    best.0
}

/// Whether a paragraph in a heading style is short enough to be one. Some documents give
/// whole clauses a heading style, which reads as body text on the page.
fn reads_as_heading(text: &str) -> bool {
    let words = text.split_whitespace().count();
    words <= 20 && (words <= 10 || !text.trim_end().ends_with(['.', '!', '?', ';', ':']))
}

/// The text after a bullet typed at the start of a paragraph, as plain text editors write lists.
fn typed_bullet(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(['•', '◦', '▪', '●', '○', '■', '□', '➢', '‣', '⁃'])?;
    let text = rest.trim_start();
    (text.len() < rest.len() && !text.is_empty()).then_some(text)
}

fn is_bullet(label: &str) -> bool {
    label == "o" || !label.chars().any(char::is_alphanumeric)
}

pub(in crate::formats) fn roman(mut number: usize) -> String {
    let mut out = String::new();
    for (value, numeral) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while number >= value {
            out.push_str(numeral);
            number -= value;
        }
    }
    out
}
