use std::borrow::Cow;

use quick_xml::events::BytesStart;

use super::package::Document;
use super::styles::Styles;
use super::xml::{Body, attribute, attributes, count};
use super::{Budget, Paged, Pages};
use crate::ExtractError;
use crate::model::Block;

const MAX_COLUMNS: u32 = 16_384;
const MAX_ROWS: u32 = 1 << 24;

/// Converts each visible sheet, in document order, to one page.
pub(super) fn read(
    document: &mut Document<'_>,
    styles: &mut Styles,
    wanted: Pages,
) -> Result<Paged, ExtractError> {
    let mut sheets = Sheets {
        wanted,
        total: 0,
        pages: Vec::new(),
        stack: Vec::new(),
        sheet: None,
        text: String::new(),
        space: false,
        value: String::new(),
        budget: Budget::default(),
    };
    document.read(styles, &mut sheets)?;
    Ok(Paged {
        total: sheets.total,
        pages: sheets.pages,
    })
}

struct Sheets {
    wanted: Pages,
    total: usize,
    pages: Vec<(usize, Vec<Block>)>,
    stack: Vec<Node>,
    sheet: Option<Sheet>,
    /// The open cell's text so far, with whitespace collapsed.
    text: String,
    space: bool,
    /// The open cell's stored value, for a cell without text.
    value: String,
    budget: Budget,
}

#[derive(Clone, Copy, PartialEq)]
enum Node {
    Other,
    Sheet,
    Row,
    Cell,
    Paragraph,
}

#[derive(Default)]
struct Sheet {
    name: String,
    /// Hidden column ranges, as start and end columns.
    hidden: Vec<(u32, u32)>,
    columns: u32,
    rows: u32,
    row_hidden: bool,
    row_repeat: u32,
    next_column: u32,
    row: Vec<(u32, String)>,
    cell: Option<Cell>,
    /// Visible, nonempty cells in row order: row, column, text.
    cells: Vec<(u32, u32, String)>,
}

struct Cell {
    column: u32,
    repeat: u32,
    kind: Option<Kind>,
}

/// The value types whose stored value a cell without text can show.
#[derive(Clone, Copy)]
enum Kind {
    Number,
    Percentage,
    Date,
    Time,
    Boolean,
    Text,
}

impl Body for Sheets {
    fn open(&mut self, element: &BytesStart<'_>, styles: &Styles) -> Result<bool, ExtractError> {
        let parent = self.stack.last().copied();
        let node = match (element.name().as_ref(), self.sheet.as_mut()) {
            ("table:table", None) => {
                let style = attribute(element, "table:style-name");
                if styles.table(style.as_deref()).2 {
                    return Ok(false);
                }
                self.total += 1;
                if !self.wanted.contains(self.total) {
                    return Ok(false);
                }
                self.sheet = Some(Sheet {
                    name: attribute(element, "table:name")
                        .map(Cow::into_owned)
                        .unwrap_or_default(),
                    ..Sheet::default()
                });
                Node::Sheet
            }
            (_, None) => Node::Other,
            ("table:table-column", Some(sheet)) => {
                let repeat = count(element, "table:number-columns-repeated");
                let end = sheet.columns.saturating_add(repeat).min(MAX_COLUMNS);
                if end > sheet.columns
                    && attribute(element, "table:visibility")
                        .is_some_and(|value| value != "visible")
                {
                    sheet.hidden.push((sheet.columns, end));
                }
                sheet.columns = end;
                return Ok(false);
            }
            ("table:table-row", Some(sheet)) => {
                sheet.row_hidden =
                    attribute(element, "table:visibility").is_some_and(|value| value != "visible");
                sheet.row_repeat = count(element, "table:number-rows-repeated");
                sheet.next_column = 0;
                sheet.row.clear();
                Node::Row
            }
            (name @ ("table:table-cell" | "table:covered-table-cell"), Some(sheet))
                if parent == Some(Node::Row) =>
            {
                let column = sheet.next_column;
                let mut repeat = 1;
                let mut kind = None;
                self.value.clear();
                for (key, value) in attributes(
                    element,
                    &[
                        "table:number-columns-repeated",
                        "office:value-type",
                        "office:value",
                        "office:date-value",
                        "office:time-value",
                        "office:boolean-value",
                        "office:string-value",
                    ],
                ) {
                    match key {
                        "table:number-columns-repeated" => {
                            repeat = value.trim().parse().unwrap_or(1).max(1);
                        }
                        "office:value-type" => {
                            kind = match value.trim() {
                                "float" | "currency" => Some(Kind::Number),
                                "percentage" => Some(Kind::Percentage),
                                "date" => Some(Kind::Date),
                                "time" => Some(Kind::Time),
                                "boolean" => Some(Kind::Boolean),
                                "string" => Some(Kind::Text),
                                _ => None,
                            };
                        }
                        "office:value"
                        | "office:date-value"
                        | "office:time-value"
                        | "office:boolean-value"
                        | "office:string-value" => {
                            self.value.push_str(value.trim());
                        }
                        _ => {}
                    }
                }
                sheet.next_column = column.saturating_add(repeat);
                if name == "table:covered-table-cell" || sheet.row_hidden || column >= MAX_COLUMNS {
                    return Ok(false);
                }
                sheet.cell = Some(Cell {
                    column,
                    repeat,
                    kind,
                });
                self.text.clear();
                self.space = false;
                Node::Cell
            }
            ("text:p" | "text:h", Some(_)) if parent == Some(Node::Cell) => {
                self.space = true;
                Node::Paragraph
            }
            ("text:s" | "text:tab" | "text:line-break", Some(_)) => {
                self.space = true;
                return Ok(false);
            }
            (
                "office:annotation" | "table:shapes" | "draw:frame" | "draw:custom-shape"
                | "draw:g" | "text:note" | "table:table" | "office:forms" | "table:table-source"
                | "table:scenario",
                Some(_),
            ) => return Ok(false),
            _ if parent == Some(Node::Paragraph) => Node::Paragraph,
            _ => Node::Other,
        };
        self.stack.push(node);
        Ok(true)
    }

    fn close(&mut self, _: &Styles) -> Result<(), ExtractError> {
        let node = self.stack.pop();
        let Some(sheet) = &mut self.sheet else {
            return Ok(());
        };
        match node {
            Some(Node::Cell) if self.stack.last() == Some(&Node::Row) => {
                let Some(cell) = sheet.cell.take() else {
                    return Ok(());
                };
                let text = if self.text.is_empty() {
                    match cell.kind.and_then(|kind| value(kind, &self.value)) {
                        Some(text) => text,
                        None => return Ok(()),
                    }
                } else {
                    self.text.clone()
                };
                let end = cell.column.saturating_add(cell.repeat).min(MAX_COLUMNS);
                for column in cell.column..end {
                    let range = sheet.hidden.partition_point(|&(_, end)| end <= column);
                    if sheet
                        .hidden
                        .get(range)
                        .is_none_or(|&(start, _)| column < start)
                    {
                        self.budget.cells(1)?;
                        self.budget.text(text.len())?;
                        sheet.row.push((column, text.clone()));
                    }
                }
            }
            Some(Node::Row) => {
                let first = sheet.rows;
                sheet.rows = sheet.rows.saturating_add(sheet.row_repeat).min(MAX_ROWS);
                if !sheet.row_hidden && !sheet.row.is_empty() {
                    let text = sheet.row.iter().map(|(_, text)| text.len()).sum();
                    for row in first..sheet.rows {
                        self.budget.cells(sheet.row.len())?;
                        self.budget.text(text)?;
                        sheet.cells.extend(
                            sheet
                                .row
                                .iter()
                                .map(|(column, text)| (row, *column, text.clone())),
                        );
                    }
                }
            }
            Some(Node::Sheet) => {
                if let Some(sheet) = self.sheet.take() {
                    let blocks = layout(&sheet.name, sheet.cells, &mut self.budget)?;
                    self.pages.push((self.total, blocks));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if self.stack.last() != Some(&Node::Paragraph) {
            return;
        }
        for char in text.chars() {
            if char.is_whitespace() {
                self.space = true;
            } else if !char.is_control() {
                if self.space && !self.text.is_empty() {
                    self.text.push(' ');
                }
                self.space = false;
                self.text.push(char);
            }
        }
    }
}

/// The text a cell shows when the file stores only its value.
fn value(kind: Kind, value: &str) -> Option<String> {
    let number = || value.parse::<f64>().ok();
    let text = match kind {
        Kind::Number => general(number()?),
        Kind::Percentage => format!("{}%", general(number()? * 100.0)),
        Kind::Date => value.trim_end_matches("T00:00:00").replacen('T', " ", 1),
        Kind::Time => duration(value)?,
        Kind::Boolean => match value {
            "true" => "TRUE".to_owned(),
            _ => "FALSE".to_owned(),
        },
        Kind::Text => value.to_owned(),
    };
    (!text.is_empty()).then_some(text)
}

/// A number as a spreadsheet's General format shows it, to 15 significant digits.
fn general(number: f64) -> String {
    if !number.is_finite() {
        return String::new();
    }
    if number == number.trunc() && number.abs() < 1e15 {
        return format!("{number:.0}");
    }
    let digits = 14 - number.abs().log10().floor() as i32;
    let rounded = format!("{number:.*}", digits.clamp(0, 15) as usize);
    let trimmed = rounded.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_owned()
}

/// An ISO 8601 duration such as `PT12H30M05S` as `12:30:05`.
fn duration(text: &str) -> Option<String> {
    let rest = text
        .strip_prefix("PT")
        .or_else(|| text.strip_prefix("-PT"))?;
    let mut parts = [0f64; 3];
    let mut number = String::new();
    for char in rest.chars() {
        match char {
            'H' | 'M' | 'S' => {
                let index = match char {
                    'H' => 0,
                    'M' => 1,
                    _ => 2,
                };
                parts[index] = number.parse().ok()?;
                number.clear();
            }
            _ => number.push(char),
        }
    }
    Some(format!(
        "{:02}:{:02}:{:02}",
        parts[0] as u64,
        parts[1] as u64,
        parts[2].round() as u64
    ))
}

/// Lays out a sheet as XLSX sheets are: the name as a heading, single-cell title rows above the
/// table and note rows below it as paragraphs, and the used range between them as a table
/// without empty rows or columns.
fn layout(
    name: &str,
    cells: Vec<(u32, u32, String)>,
    budget: &mut Budget,
) -> Result<Vec<Block>, ExtractError> {
    let mut columns: Vec<u32> = cells.iter().map(|(_, column, _)| *column).collect();
    columns.sort_unstable();
    columns.dedup();
    let rows = cells.chunk_by(|a, b| a.0 == b.0).count();
    budget.cells(
        rows.saturating_mul(columns.len())
            .saturating_sub(cells.len()),
    )?;
    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows);
    let mut current = None;
    for (row, column, text) in cells {
        if current != Some(row) {
            current = Some(row);
            grid.push(vec![String::new(); columns.len()]);
        }
        if let (Some(cells), Ok(index)) = (grid.last_mut(), columns.binary_search(&column)) {
            cells[index] = text;
        }
    }
    let filled = |row: &[String]| row.iter().filter(|cell| !cell.is_empty()).count();
    let titles = grid.iter().take_while(|row| filled(row) <= 1).count();
    let notes = grid[titles..]
        .iter()
        .rev()
        .take_while(|row| filled(row) <= 1)
        .count();
    let table_rows = grid.len() - titles - notes;
    let mut blocks = vec![Block::Heading {
        level: 1,
        text: name.to_owned(),
    }];
    let mut rows = grid.into_iter();
    blocks.extend(rows.by_ref().take(titles).map(paragraph));
    let table = without_empty_columns(rows.by_ref().take(table_rows).collect());
    if table.first().is_some_and(|row| row.len() > 1) {
        blocks.push(Block::Table(table));
    } else {
        blocks.extend(table.into_iter().map(paragraph));
    }
    blocks.extend(rows.map(paragraph));
    Ok(blocks)
}

fn paragraph(row: Vec<String>) -> Block {
    let texts: Vec<String> = row.into_iter().filter(|cell| !cell.is_empty()).collect();
    Block::Paragraph(texts.join(" "))
}

fn without_empty_columns(mut table: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let width = table.first().map_or(0, Vec::len);
    let used: Vec<bool> = (0..width)
        .map(|column| table.iter().any(|row| !row[column].is_empty()))
        .collect();
    if used.iter().all(|&used| used) {
        return table;
    }
    for row in &mut table {
        let mut column = 0;
        row.retain(|_| {
            column += 1;
            used[column - 1]
        });
    }
    table
}

#[cfg(test)]
mod tests {
    use super::{duration, general};

    #[test]
    fn formats_stored_values() {
        assert_eq!(general(1234.0), "1234");
        assert_eq!(general(0.1 + 0.2), "0.3");
        assert_eq!(general(-2.5), "-2.5");
        assert_eq!(general(1.0 / 3.0), "0.333333333333333");
        assert_eq!(duration("PT12H30M05S").as_deref(), Some("12:30:05"));
    }
}
