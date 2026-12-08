use super::pages::{Mark, flatten};
use crate::ExtractError;

/// Word tables have at most 63 cells in a row, so longer row definitions are corrupt.
const MAX_CELLS: usize = 63;
/// Cell edges closer than this, in twips, are one column boundary.
const TOLERANCE: i32 = 30;

/// The most table cells, after laying rows out on their column grid, across one document.
const MAX_TABLE_CELLS: usize = 1 << 22;

/// Adds `cells` to the document's count of table cells, failing past the limit.
pub(super) fn count_cells(used: &mut usize, cells: usize) -> Result<(), ExtractError> {
    *used = used.saturating_add(cells);
    if *used > MAX_TABLE_CELLS {
        return Err(ExtractError::TooLarge);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Merge {
    #[default]
    None,
    Continue,
}

/// A row's cell layout, from `\trowd` and the `\cellx` words that follow it.
#[derive(Clone, Debug, Default)]
pub(super) struct RowDefinition {
    pub(super) left: i32,
    /// Each cell's right edge in twips and whether it continues a merged cell.
    cells: Vec<(i32, Merge)>,
    pub(super) next: Merge,
}

impl RowDefinition {
    pub(super) fn cell(&mut self, right: i32) {
        let merge = std::mem::take(&mut self.next);
        if self.cells.len() < MAX_CELLS {
            self.cells.push((right, merge));
        }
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
        let cell = std::mem::take(&mut self.cell);
        if self.cells.len() < MAX_CELLS {
            self.cells.push(cell);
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
    /// and a table with one filled cell, such as a box around text, becomes that cell's
    /// content. `used` counts the grid cells laid out in the document so far.
    pub(super) fn finish(mut self, used: &mut usize) -> Result<Vec<Mark>, ExtractError> {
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
            .flat_map(|(definition, _)| definition.cells.iter().map(|(right, _)| *right))
            .collect();
        edges.sort_unstable();
        edges.dedup_by(|edge, kept| edge.saturating_sub(*kept) <= TOLERANCE);
        let column =
            |edge: i32| edges.partition_point(|kept| *kept <= edge.saturating_add(TOLERANCE));
        let spans: Vec<Vec<usize>> = self
            .rows
            .iter()
            .map(|(definition, cells)| {
                let mut left = column(definition.left);
                (0..cells.len())
                    .map(|index| {
                        let Some((right, _)) = definition.cells.get(index) else {
                            return 1;
                        };
                        let right = column(*right);
                        let span = right.saturating_sub(left).max(1);
                        left = left.max(right);
                        span
                    })
                    .collect()
            })
            .collect();
        let width = spans
            .iter()
            .map(|row| row.iter().sum::<usize>())
            .max()
            .unwrap_or(0);
        count_cells(used, width.saturating_mul(spans.len()))?;
        let mut grid: Vec<Vec<String>> = self
            .rows
            .into_iter()
            .zip(spans)
            .map(|((definition, cells), spans)| {
                let mut row = Vec::with_capacity(width);
                for (index, (marks, span)) in cells.into_iter().zip(spans).enumerate() {
                    let merged = definition.cells.get(index).map(|(_, merge)| *merge);
                    row.push(match merged {
                        Some(Merge::Continue) => String::new(),
                        _ => flatten(marks),
                    });
                    row.resize(row.len() + span - 1, String::new());
                }
                row.resize(width, String::new());
                row
            })
            .collect();
        let filled: Vec<bool> = (0..width)
            .map(|column| grid.iter().any(|row| !row[column].is_empty()))
            .collect();
        for row in &mut grid {
            let mut filled = filled.iter();
            row.retain(|_| filled.next() == Some(&true));
        }
        grid.retain(|row| row.iter().any(|cell| !cell.is_empty()));
        Ok(match grid.as_mut_slice() {
            [] => Vec::new(),
            [row] if row.len() == 1 => vec![Mark::Paragraph(std::mem::take(&mut row[0]))],
            _ => vec![Mark::Table(grid)],
        })
    }
}
