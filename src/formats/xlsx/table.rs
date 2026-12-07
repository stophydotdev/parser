use std::collections::BTreeMap;

use super::sheet::{Cell, Range, Sheet, Text};
use super::strings::SharedStrings;
use super::{Budget, ExtractError};
use crate::model::Block;

/// Lays out a sheet: the name as a heading, title rows above the table and note rows below it
/// as paragraphs, and the used range in between as a table without empty rows or columns.
pub(super) fn blocks(
    name: &str,
    sheet: Sheet,
    strings: &SharedStrings,
    budget: &mut Budget,
) -> Result<Vec<Block>, ExtractError> {
    let grid = grid(sheet, strings, budget)?;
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
    blocks.extend(table_blocks(rows.by_ref().take(table_rows).collect()));
    blocks.extend(rows.map(paragraph));
    Ok(blocks)
}

fn table_blocks(table: Vec<Vec<String>>) -> Vec<Block> {
    let table = without_empty_columns(table);
    if table.first().is_some_and(|row| row.len() > 1) {
        vec![Block::Table(table)]
    } else {
        table.into_iter().map(paragraph).collect()
    }
}

fn filled(row: &[String]) -> usize {
    row.iter().filter(|cell| !cell.is_empty()).count()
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

/// Builds the dense grid of rows and columns that hold at least one visible value.
fn grid(
    sheet: Sheet,
    strings: &SharedStrings,
    budget: &mut Budget,
) -> Result<Vec<Vec<String>>, ExtractError> {
    let Sheet { mut cells, merges } = sheet;
    if !cells.is_sorted_by_key(|cell| (cell.row, cell.column)) {
        cells.sort_by_key(|cell| (cell.row, cell.column));
    }
    cells.dedup_by_key(|cell| (cell.row, cell.column));
    unmerge(&mut cells, merges);
    let mut columns: Vec<u32> = cells.iter().map(|cell| cell.column).collect();
    columns.sort_unstable();
    columns.dedup();
    let rows = cells
        .chunk_by(|first, second| first.row == second.row)
        .count();
    budget.cells(
        rows.saturating_mul(columns.len())
            .saturating_sub(cells.len()),
    )?;
    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows);
    let mut current = None;
    for cell in cells {
        if current != Some(cell.row) {
            current = Some(cell.row);
            grid.push(vec![String::new(); columns.len()]);
        }
        let text = match cell.text {
            Text::Shared(index) => strings.get(index).unwrap_or_default().to_owned(),
            Text::Owned(text) => text,
        };
        if let (Some(row), Ok(column)) = (grid.last_mut(), columns.binary_search(&cell.column)) {
            row[column] = text;
        }
    }
    Ok(grid)
}

/// Excel shows only the top-left value of a merged range; generators sometimes repeat it in
/// every covered cell. Sweeps rows in order, keeping merges that started above, keyed by their
/// left column.
fn unmerge(cells: &mut Vec<Cell>, mut merges: Vec<Range>) {
    if merges.is_empty() {
        return;
    }
    merges.sort_unstable_by_key(|merge| merge.top);
    let mut pending = merges.into_iter().peekable();
    let mut active: BTreeMap<u32, Range> = BTreeMap::new();
    cells.retain(|cell| {
        while let Some(merge) = pending.next_if(|merge| merge.top <= cell.row) {
            active.insert(merge.left, merge);
        }
        while let Some((&left, merge)) = active.range(..=cell.column).next_back() {
            if merge.bottom >= cell.row {
                return cell.column > merge.right
                    || (cell.row, cell.column) == (merge.top, merge.left);
            }
            active.remove(&left);
        }
        true
    });
}
