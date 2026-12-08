use std::borrow::Cow;

use quick_xml::events::{BytesStart, Event};

use super::numfmt;
use super::strings::{SharedStrings, push_clean, push_reference};
use super::styles::Styles;
use super::xml::{truthy, xml_error};
use super::{Budget, ExtractError};
use crate::formats::ooxml::{Xml, attr};
use crate::render::Emphasis;

const MAX_COLUMNS: u32 = 16_384;
const MAX_ROWS: u32 = 1_048_576;

/// A visible, non-empty cell.
pub(super) struct Cell {
    pub row: u32,
    pub column: u32,
    pub text: Text,
    pub emphasis: Emphasis,
    pub invisible: bool,
    pub indented: bool,
}

/// Cell text; shared strings stay indexes so repeated long strings cost nothing until rendered.
pub(super) enum Text {
    Shared(usize),
    Owned(String),
}

#[derive(Clone, Copy)]
pub(super) struct Range {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

#[derive(Default)]
pub(super) struct Sheet {
    pub cells: Vec<Cell>,
    pub merges: Vec<Range>,
    /// The top-left row and column of each hyperlinked range, with its relationship id.
    pub links: Vec<(u32, u32, String)>,
    /// Relationship ids of the sheet's tables.
    pub tables: Vec<String>,
    /// Whether the sheet has drawings, such as shapes, pictures or charts.
    pub drawn: bool,
}

pub(super) struct Context<'a> {
    pub strings: &'a SharedStrings,
    pub styles: &'a Styles,
    pub date1904: bool,
}

#[derive(Clone, Copy)]
enum Kind {
    Number,
    Shared,
    Inline,
    Formula,
    Boolean,
    Error,
    Date,
}

struct Pending {
    row: u32,
    column: u32,
    style: usize,
    kind: Kind,
}

#[derive(Default)]
struct State {
    sheet: Sheet,
    hidden_columns: Vec<bool>,
    next_row: u32,
    row: u32,
    row_hidden: bool,
    next_column: u32,
    pending: Option<Pending>,
    capture: bool,
    phonetic: bool,
    raw: String,
}

/// Streams a worksheet's cells, skipping hidden rows and columns.
pub(super) fn read(
    xml: &mut Xml<'_, '_>,
    context: &Context<'_>,
    budget: &mut Budget,
) -> Result<Sheet, ExtractError> {
    let mut state = State::default();
    let mut buffer = Vec::new();
    loop {
        match xml
            .read_event_into(&mut buffer)
            .map_err(|error| xml_error(&error))?
        {
            Event::Start(element) => state.open(&element, false),
            Event::Empty(element) => state.open(&element, true),
            Event::End(element) => match element.local_name().as_ref() {
                "c" => state.close_cell(context, budget)?,
                "v" | "t" => state.capture = false,
                "rPh" => state.phonetic = false,
                _ => {}
            },
            Event::Text(text) if state.capture => state.raw.push_str(&text),
            Event::GeneralRef(reference) if state.capture => {
                push_reference(&mut state.raw, &reference);
            }
            Event::Eof => return Ok(state.sheet),
            _ => {}
        }
        buffer.clear();
    }
}

impl State {
    fn open(&mut self, element: &BytesStart<'_>, empty: bool) {
        match element.local_name().as_ref() {
            "row" => {
                self.row = attr(element, "r")
                    .and_then(|row| row.parse::<u32>().ok())
                    .filter(|row| (1..=MAX_ROWS).contains(row))
                    .map_or(self.next_row, |row| row - 1);
                self.next_row = self.row + 1;
                self.next_column = 0;
                self.row_hidden = attr(element, "hidden").is_some_and(|value| truthy(&value));
            }
            "c" => self.open_cell(element, empty),
            "v" => self.capture = self.pending.is_some(),
            "t" => self.capture = self.pending.is_some() && !self.phonetic,
            "rPh" => self.phonetic = true,
            "col" if truthy(attr(element, "hidden").as_deref().unwrap_or_default()) => {
                let bound = |name| {
                    attr(element, name)
                        .and_then(|value| value.parse::<u32>().ok())
                        .map(|value| value.clamp(1, MAX_COLUMNS) as usize)
                };
                if let (Some(min), Some(max)) = (bound("min"), bound("max"))
                    && min > self.hidden_columns.len()
                    && min <= max
                {
                    self.hidden_columns.resize(min - 1, false);
                    self.hidden_columns.resize(max, true);
                }
            }
            "mergeCell" => {
                if let Some(range) = attr(element, "ref").and_then(|text| range(&text)) {
                    self.sheet.merges.push(range);
                }
            }
            "drawing" => self.sheet.drawn = true,
            "tablePart" => self
                .sheet
                .tables
                .extend(attr(element, "id").map(Cow::into_owned)),
            "hyperlink" => {
                let start = attr(element, "ref")
                    .and_then(|text| reference(text.split(':').next().unwrap_or_default()));
                if let (Some((row, column)), Some(id)) = (start, attr(element, "id")) {
                    self.sheet.links.push((row, column, id.into_owned()));
                }
            }
            _ => {}
        }
    }

    fn open_cell(&mut self, element: &BytesStart<'_>, empty: bool) {
        let mut position = None;
        let mut style = 0;
        let mut kind = Kind::Number;
        for attribute in element.attributes().with_checks(false).flatten() {
            match attribute.key.local_name().as_ref() {
                "r" => position = reference(&attribute.value),
                "s" => style = attribute.value.parse().unwrap_or(0),
                "t" => {
                    kind = match attribute.value.as_ref() {
                        "s" => Kind::Shared,
                        "inlineStr" => Kind::Inline,
                        "str" => Kind::Formula,
                        "b" => Kind::Boolean,
                        "e" => Kind::Error,
                        "d" => Kind::Date,
                        _ => Kind::Number,
                    }
                }
                _ => {}
            }
        }
        let (row, column) = position.unwrap_or((self.row, self.next_column));
        self.next_column = column + 1;
        let hidden = self.row_hidden
            || self
                .hidden_columns
                .get(column as usize)
                .is_some_and(|&hidden| hidden);
        self.raw.clear();
        self.pending = (!empty && !hidden).then_some(Pending {
            row,
            column,
            style,
            kind,
        });
    }

    fn close_cell(
        &mut self,
        context: &Context<'_>,
        budget: &mut Budget,
    ) -> Result<(), ExtractError> {
        self.capture = false;
        let Some(cell) = self.pending.take() else {
            return Ok(());
        };
        if let Some(text) = value(&cell, &self.raw, context) {
            budget.cells(1)?;
            budget.text(match &text {
                Text::Shared(index) => context.strings.get(*index).map_or(0, str::len),
                Text::Owned(text) => text.len(),
            })?;
            self.sheet.cells.push(Cell {
                row: cell.row,
                column: cell.column,
                text,
                emphasis: context.styles.emphasis(cell.style),
                invisible: context.styles.invisible(cell.style),
                indented: context.styles.indented(cell.style),
            });
        }
        Ok(())
    }
}

/// The text Excel shows for a cell, or `None` when it shows nothing.
fn value(cell: &Pending, raw: &str, context: &Context<'_>) -> Option<Text> {
    let trimmed = raw.trim();
    let format = context.styles.format(cell.style);
    let text = match cell.kind {
        Kind::Shared => {
            let index = trimmed.parse().ok()?;
            return context
                .strings
                .get(index)
                .filter(|text| !text.is_empty())
                .map(|_| Text::Shared(index));
        }
        Kind::Boolean => match trimmed {
            "1" | "true" => "TRUE".to_owned(),
            "0" | "false" => "FALSE".to_owned(),
            _ => return None,
        },
        Kind::Error => trimmed.to_owned(),
        Kind::Date => match numfmt::serial(trimmed, context.date1904) {
            Some(serial) if format.is_date() => format.format(serial, context.date1904),
            _ => trimmed.to_owned(),
        },
        Kind::Number => match trimmed.parse::<f64>() {
            Ok(number) => format.format(number, context.date1904),
            Err(_) => clean(raw),
        },
        Kind::Inline | Kind::Formula => clean(raw),
    };
    (!text.is_empty()).then_some(Text::Owned(text))
}

fn clean(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    push_clean(&mut text, raw);
    text
}

/// Parses an `A1`-style reference into a zero-based row and column.
fn reference(text: &str) -> Option<(u32, u32)> {
    let split = text.find(|char: char| char.is_ascii_digit())?;
    let (letters, digits) = text.split_at(split);
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let column = letters.bytes().try_fold(0u32, |column, byte| {
        byte.is_ascii_alphabetic()
            .then(|| column * 26 + u32::from(byte.to_ascii_uppercase() - b'A') + 1)
    })?;
    let row = digits.parse::<u32>().ok()?;
    if !(1..=MAX_ROWS).contains(&row) || column > MAX_COLUMNS {
        return None;
    }
    Some((row - 1, column - 1))
}

pub(super) fn range(text: &str) -> Option<Range> {
    let (start, end) = text.split_once(':')?;
    let (top, left) = reference(start)?;
    let (bottom, right) = reference(end)?;
    Some(Range {
        top: top.min(bottom),
        left: left.min(right),
        bottom: top.max(bottom),
        right: left.max(right),
    })
}

#[cfg(test)]
mod tests {
    use super::reference;

    #[test]
    fn references_are_zero_based() {
        assert_eq!(reference("A1"), Some((0, 0)));
        assert_eq!(reference("AB12"), Some((11, 27)));
        assert_eq!(reference("XFD1048576"), Some((1_048_575, 16_383)));
        assert_eq!(reference("XFE1"), None);
        assert_eq!(reference("A0"), None);
        assert_eq!(reference("12"), None);
    }
}
