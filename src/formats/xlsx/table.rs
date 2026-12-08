use std::collections::{BTreeMap, HashMap};

use super::sheet::{Cell, Range, Sheet, Text};
use super::strings::SharedStrings;
use super::{Budget, ExtractError};
use crate::formats::ooxml::item;
use crate::model::Block;
use crate::render::{Emphasis, Inline};

/// Link URLs by the zero-based row and column of the cell they start at.
pub(super) type Links = HashMap<(u32, u32), String>;

/// Lays out a sheet's cells: title rows above the table and note rows below it as paragraphs,
/// and the used range in between as a table without empty rows or columns.
pub(super) fn blocks(
    sheet: Sheet,
    strings: &SharedStrings,
    links: &Links,
    headers: &[Range],
    budget: &mut Budget,
) -> Result<Vec<Block>, ExtractError> {
    let (grid, indents) = grid(sheet, strings, links, headers, budget)?;
    let titles = grid
        .iter()
        .take_while(|row| filled(row) <= 1 || is_label(row))
        .count();
    let notes = grid[titles..]
        .iter()
        .rev()
        .take_while(|row| filled(row) <= 1)
        .count();
    let table_rows = grid.len() - titles - notes;
    let mut blocks = Vec::new();
    let mut rows = grid.into_iter().zip(indents);
    paragraphs(&mut blocks, rows.by_ref().take(titles));
    let (table, indents): (Vec<_>, Vec<_>) = rows.by_ref().take(table_rows).unzip();
    let table = without_empty_columns(table);
    if table.first().is_some_and(|row| row.len() > 1) {
        blocks.push(Block::Table(table));
    } else {
        paragraphs(&mut blocks, table.into_iter().zip(indents));
    }
    paragraphs(&mut blocks, rows);
    Ok(blocks)
}

fn filled(row: &[String]) -> usize {
    row.iter().filter(|cell| !cell.is_empty()).count()
}

/// A label and its value, such as `Total =` and a number, rather than a table header.
fn is_label(row: &[String]) -> bool {
    let mut cells = row.iter().filter(|cell| !cell.is_empty());
    matches!(
        (cells.next(), cells.next(), cells.next()),
        (Some(label), Some(_), None) if label.trim_end_matches('*').ends_with(['=', ':'])
    )
}

/// Writes rows outside a table as paragraphs, gathering indented or bulleted ones into a list,
/// which is how a sheet lays out points under a heading.
fn paragraphs(blocks: &mut Vec<Block>, rows: impl IntoIterator<Item = (Vec<String>, bool)>) {
    const BULLETS: [char; 5] = ['•', '▪', '◦', '‣', '○'];
    for (row, indented) in rows {
        let texts: Vec<String> = row.into_iter().filter(|cell| !cell.is_empty()).collect();
        let mut text = texts.join(" ");
        let bulleted = text.starts_with(BULLETS);
        if bulleted {
            text = text.trim_start_matches(BULLETS).trim_start().to_owned();
        }
        if !indented && !bulleted {
            if text.starts_with(['#', '>']) {
                text.insert(0, '\\');
            }
            blocks.push(Block::Paragraph(text));
            continue;
        }
        let item = item(0, None, text);
        match blocks.last_mut() {
            Some(Block::List(items)) => items.push(item),
            _ => blocks.push(Block::List(vec![item])),
        }
    }
}

pub(in crate::formats) fn without_empty_columns(mut table: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let width = table.iter().map(Vec::len).max().unwrap_or(0);
    let used: Vec<bool> = (0..width)
        .map(|column| {
            table
                .iter()
                .any(|row| row.get(column).is_some_and(|cell| !cell.is_empty()))
        })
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

/// Builds the dense grid of rows and columns that hold at least one visible value. Cells keep
/// their font emphasis unless most of the sheet shares it, which makes it the plain look. White
/// text on no fill is hidden, except in table header rows, whose table style fills them.
fn grid(
    sheet: Sheet,
    strings: &SharedStrings,
    links: &Links,
    headers: &[Range],
    budget: &mut Budget,
) -> Result<(Vec<Vec<String>>, Vec<bool>), ExtractError> {
    let Sheet {
        mut cells, merges, ..
    } = sheet;
    cells.retain(|cell| {
        !cell.look.invisible
            || headers.iter().any(|header| {
                header.top == cell.row && (header.left..=header.right).contains(&cell.column)
            })
    });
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
    let emphasized = cells
        .iter()
        .filter(|cell| cell.look.emphasis != Emphasis::default())
        .count();
    let plain_look = emphasized * 2 > cells.len();
    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows);
    let mut indents = Vec::with_capacity(rows);
    let mut current = None;
    for cell in cells {
        if current != Some(cell.row) {
            current = Some(cell.row);
            grid.push(vec![String::new(); columns.len()]);
            indents.push(cell.look.indented);
        }
        let link = links.get(&(cell.row, cell.column)).map(String::as_str);
        let emphasis = if plain_look {
            Emphasis::default()
        } else {
            cell.look.emphasis
        };
        let text = match cell.text {
            Text::Shared(index) => match (strings.styled(index), link) {
                (Some(styled), None) => styled.to_owned(),
                _ => decorate(strings.get(index).unwrap_or_default(), emphasis, link),
            },
            Text::Owned(text) => decorate(&text, emphasis, link),
        };
        if let (Some(row), Ok(column)) = (grid.last_mut(), columns.binary_search(&cell.column)) {
            row[column] = text;
        }
    }
    Ok((grid, indents))
}

/// Writes literal cell text without treating markup typed into a cell as HTML.
fn decorate(text: &str, emphasis: Emphasis, link: Option<&str>) -> String {
    if emphasis == Emphasis::default()
        && link.is_none()
        && memchr::memchr(b'<', text.as_bytes()).is_none()
    {
        return text.to_owned();
    }
    let mut inline = Inline::default();
    if let Some(link) = link {
        inline.start_link(link);
    }
    inline.text(text, emphasis);
    inline.finish()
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

#[cfg(test)]
mod tests {
    use super::{Emphasis, decorate};

    #[test]
    fn keeps_literal_tags_visible_in_plain_cells() {
        assert_eq!(
            decorate(r#"<a href="x">Visit</a>"#, Emphasis::default(), None),
            r#"\<a href="x">Visit\</a>"#
        );
        assert_eq!(decorate("x < 7", Emphasis::default(), None), "x < 7");
    }
}
