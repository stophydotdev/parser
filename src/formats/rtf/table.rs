use super::pages::{Mark, flatten};
use crate::ExtractError;
use crate::model::Block;

/// Word tables have at most 63 cells in a row, so longer row definitions are corrupt.
const MAX_CELLS: usize = 63;
/// Cell edges closer than this, in twips, are one column boundary.
const TOLERANCE: i32 = 30;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Merge {
    #[default]
    None,
    Continue,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CellDefinition {
    /// The cell's right edge in twips, from `\cellx`.
    right: i32,
    merge: Merge,
}

/// A row's cell layout, from `\trowd` and the `\cellx` words that follow it.
#[derive(Clone, Debug, Default)]
pub(super) struct RowDefinition {
    left: i32,
    cells: Vec<CellDefinition>,
    next: Merge,
}

impl RowDefinition {
    pub(super) fn left(&mut self, left: i32) {
        self.left = left;
    }

    /// Marks the next cell as a continuation of a merged cell.
    pub(super) fn merge(&mut self) {
        self.next = Merge::Continue;
    }

    pub(super) fn cell(&mut self, right: i32) {
        if self.cells.len() < MAX_CELLS {
            self.cells.push(CellDefinition {
                right,
                merge: self.next,
            });
        }
        self.next = Merge::None;
    }

    pub(super) fn len(&self) -> usize {
        self.cells.len()
    }
}

/// A table being read: finished rows, the current row's cells, and the current cell.
#[derive(Debug, Default)]
pub(super) struct Table {
    rows: Vec<(RowDefinition, Vec<Vec<Mark>>)>,
    cells: Vec<Vec<Mark>>,
    pub(super) cell: Vec<Mark>,
}

impl Table {
    pub(super) fn end_cell(&mut self) {
        if self.cells.len() < MAX_CELLS {
            self.cells.push(std::mem::take(&mut self.cell));
        } else {
            self.cell.clear();
        }
    }

    pub(super) fn end_row(&mut self, definition: RowDefinition) {
        if !self.cell.is_empty() {
            self.end_cell();
        }
        self.rows
            .push((definition, std::mem::take(&mut self.cells)));
    }

    /// Lays the rows out on the column grid that all cell edges form, so that a cell spanning
    /// several columns keeps the cells below it aligned. Empty columns and rows are dropped,
    /// and a table with one filled cell, such as a box around text, becomes that cell's content. `budget` counts the grid cells
    /// left for the document.
    pub(super) fn finish(mut self, budget: &mut usize) -> Result<Vec<Mark>, ExtractError> {
        if !self.cells.is_empty() || !self.cell.is_empty() {
            self.end_row(RowDefinition::default());
        }
        let mut filled = self
            .rows
            .iter_mut()
            .flat_map(|(_, cells)| cells.iter_mut())
            .filter(|cell| !cell.is_empty());
        if let (Some(cell), None) = (filled.next(), filled.next()) {
            return Ok(std::mem::take(cell));
        }
        let mut edges: Vec<i32> = self
            .rows
            .iter()
            .flat_map(|(definition, _)| definition.cells.iter().map(|cell| cell.right))
            .collect();
        edges.sort_unstable();
        edges.dedup_by(|edge, kept| edge.saturating_sub(*kept) <= TOLERANCE);
        let spans: Vec<Vec<usize>> = self
            .rows
            .iter()
            .map(|(definition, cells)| spans(definition, cells.len(), &edges))
            .collect();
        let width = spans
            .iter()
            .map(|row| row.iter().sum::<usize>())
            .max()
            .unwrap_or(0);
        *budget = budget
            .checked_sub(width.saturating_mul(spans.len()))
            .ok_or(ExtractError::TooLarge)?;
        let grid = self
            .rows
            .into_iter()
            .zip(spans)
            .map(|((definition, cells), spans)| {
                let mut row = Vec::with_capacity(width);
                for ((marks, span), cell) in cells.into_iter().zip(spans).zip(
                    definition
                        .cells
                        .iter()
                        .map(Some)
                        .chain(std::iter::repeat(None)),
                ) {
                    let merged = cell.is_some_and(|cell| cell.merge == Merge::Continue);
                    row.push(if merged {
                        String::new()
                    } else {
                        flatten(marks)
                    });
                    row.resize(row.len() + span - 1, String::new());
                }
                row
            })
            .collect();
        Ok(block(grid, width).map(Mark::Block).into_iter().collect())
    }
}

/// The number of grid columns each of a row's cells covers.
fn spans(definition: &RowDefinition, cells: usize, edges: &[i32]) -> Vec<usize> {
    let column = |edge: i32| edges.partition_point(|kept| *kept <= edge.saturating_add(TOLERANCE));
    let mut left = column(definition.left);
    (0..cells)
        .map(|index| {
            let Some(cell) = definition.cells.get(index) else {
                return 1;
            };
            let right = column(cell.right);
            let span = right.saturating_sub(left).max(1);
            left = left.max(right);
            span
        })
        .collect()
}

fn block(mut grid: Vec<Vec<String>>, width: usize) -> Option<Block> {
    let filled: Vec<bool> = (0..width)
        .map(|column| {
            grid.iter()
                .any(|row| row.get(column).is_some_and(|cell| !cell.is_empty()))
        })
        .collect();
    for row in &mut grid {
        row.resize(width, String::new());
        let mut column = 0;
        row.retain(|_| {
            column += 1;
            filled[column - 1]
        });
    }
    grid.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    match grid.as_mut_slice() {
        [] => None,
        [row] if row.len() == 1 => Some(Block::Paragraph(std::mem::take(&mut row[0]))),
        _ => Some(Block::Table(grid)),
    }
}
