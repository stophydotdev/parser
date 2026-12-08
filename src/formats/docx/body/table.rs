use quick_xml::events::Event;

use super::{CellProperties, Merge, Parser, Row, Stream};
use crate::ExtractError;
use crate::formats::docx::pages::Mark;
use crate::formats::docx::xml::{number, scan};
use crate::formats::ooxml::{attr, item_line};
use crate::model::Block;

/// The most table cells, after expanding merged cells, across one document.
const MAX_TABLE_CELLS: usize = 1 << 22;
/// Word tables have at most 63 columns, so wider spans are corrupt.
const MAX_SPAN: usize = 63;

impl Parser<'_, '_> {
    pub(super) fn cell_properties(&mut self) -> Result<CellProperties, ExtractError> {
        let mut properties = CellProperties::default();
        scan(self, "tcPr", |parser, element, open| {
            match element.local_name().as_ref() {
                "tcPrChange" if open => parser.skip(&element)?,
                "gridSpan" => properties.span = number(&element).unwrap_or(1).clamp(1, MAX_SPAN),
                "vMerge" | "hMerge" if attr(&element, "val").as_deref() != Some("restart") => {
                    properties.merge = Merge::Continue;
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(properties)
    }

    fn row_properties(&mut self, row: &mut Row) -> Result<(), ExtractError> {
        scan(self, "trPr", |parser, element, open| {
            match element.local_name().as_ref() {
                "trPrChange" if open => parser.skip(&element)?,
                "gridBefore" => row.before = number(&element).unwrap_or(0).min(MAX_SPAN),
                "gridAfter" => row.after = number(&element).unwrap_or(0).min(MAX_SPAN),
                _ => {}
            }
            Ok(())
        })
    }

    pub(super) fn table(&mut self, out: &mut Stream) -> Result<(), ExtractError> {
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
                    "AlternateContent" | "Choice" | "Fallback" => {
                        self.alternate(&mut alternates, &element)?;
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
        if let (Some(text), None) = (texts.next(), texts.next()) {
            let text = text.clone();
            self.emit(out, Mark::Block(Block::Paragraph(text)));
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

/// Joins nested content into one line of inline Markdown.
pub(super) fn flatten(marks: Vec<Mark>) -> String {
    let mut parts = Vec::new();
    for mark in marks {
        match mark {
            Mark::Block(Block::Paragraph(text) | Block::Heading { text, .. }) => parts.push(text),
            Mark::Block(Block::Table(rows)) => parts.extend(rows.into_iter().map(|row| {
                row.into_iter()
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })),

            Mark::Block(Block::List(items)) => {
                parts.extend(items.iter().map(item_line));
            }
            Mark::Item(item) => parts.push(item_line(&item)),
            Mark::Candidate { paragraph, .. } => parts.push(paragraph),
            _ => {}
        }
    }
    parts.join(" ").replace('\n', " ")
}
