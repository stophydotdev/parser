use super::bands::{self, Placed};
use super::paths::{Rule, Shade};
use super::{Item, Region, SNAP, largest_font, segments, text, visual_rows};
use crate::model::Cell;

/// Rows of a ruled grid that text beside them is parted among. Fewer may be a wrapped header.
const MIN_LINED_ROWS: usize = 6;

pub(super) struct Grid {
    xs: Vec<f32>,
    ys: Vec<f32>,
    horizontal: Vec<Rule>,
    vertical: Vec<Rule>,
}

pub(super) fn grids((horizontal, vertical): (Vec<Rule>, Vec<Rule>)) -> Vec<Grid> {
    let offset = horizontal.len();
    let mut sets = Sets::new(offset + vertical.len());
    for (h, across) in horizontal.iter().enumerate() {
        for (v, down) in vertical.iter().enumerate() {
            if crosses(across, down) {
                sets.join(h, offset + v);
            }
        }
    }
    let mut grids: Vec<Grid> = sets
        .groups()
        .into_iter()
        .filter_map(|members| {
            let (hs, vs): (Vec<usize>, Vec<usize>) =
                members.into_iter().partition(|&index| index < offset);
            (hs.len() >= 2 && vs.len() >= 2).then(|| {
                Grid::new(
                    hs.iter().map(|&index| horizontal[index]).collect(),
                    vs.iter().map(|&index| vertical[index - offset]).collect(),
                )
            })
        })
        .collect();
    grids.sort_by(|a, b| b.top().total_cmp(&a.top()));
    let mut stacked: Vec<Grid> = Vec::new();
    for grid in grids {
        match stacked.last_mut() {
            Some(above) if above.stacks_onto(&grid) => {
                above.horizontal.extend(grid.horizontal);
                above.vertical.extend(grid.vertical);
                *above = Grid::new(
                    std::mem::take(&mut above.horizontal),
                    std::mem::take(&mut above.vertical),
                );
            }
            _ => stacked.push(grid),
        }
    }
    stacked
}

impl Grid {
    fn new(horizontal: Vec<Rule>, vertical: Vec<Rule>) -> Self {
        let edges = |across: &[Rule], along: &[Rule]| {
            cluster(
                across
                    .iter()
                    .map(|rule| rule.at)
                    .chain(along.iter().flat_map(|rule| [rule.start, rule.end])),
            )
        };
        let xs = edges(&vertical, &horizontal);
        let mut ys = edges(&horizontal, &vertical);
        ys.reverse();
        Self {
            xs,
            ys,
            horizontal,
            vertical,
        }
    }

    fn stacks_onto(&self, below: &Self) -> bool {
        let row = |grid: &Self| {
            let mut heights: Vec<f32> = grid.ys.windows(2).map(|pair| pair[0] - pair[1]).collect();
            heights.sort_by(f32::total_cmp);
            heights.get(heights.len() / 2).copied().unwrap_or(0.0)
        };
        let (fewer, more) = if self.xs.len() <= below.xs.len() {
            (&self.xs, &below.xs)
        } else {
            (&below.xs, &self.xs)
        };
        let aligned = fewer.len() >= 3
            && fewer
                .iter()
                .all(|x| more.iter().any(|other| (x - other).abs() <= 2.0 * SNAP));
        let gap = self.bottom() - below.top();
        aligned
            && (self.left() - below.left()).abs() <= 2.0 * SNAP
            && (self.right() - below.right()).abs() <= 2.0 * SNAP
            && gap >= -SNAP
            && gap <= row(self).max(row(below)) * 1.5
    }

    fn left(&self) -> f32 {
        self.xs[0]
    }

    fn right(&self) -> f32 {
        self.xs[self.xs.len() - 1]
    }

    fn top(&self) -> f32 {
        self.ys[0]
    }

    fn bottom(&self) -> f32 {
        self.ys[self.ys.len() - 1]
    }

    pub(super) fn area(&self) -> Region {
        Region {
            left: self.left(),
            right: self.right(),
            top: self.top(),
            bottom: self.bottom(),
            splits: Vec::new(),
        }
    }

    pub(super) fn within(&self, region: &Region) -> bool {
        self.left() >= region.left - 2.0 * SNAP
            && self.right() <= region.right + 2.0 * SNAP
            && self.top() < region.top - SNAP
            && self.bottom() > region.bottom + SNAP
    }

    pub(super) fn contains(&self, x: f32, y: f32) -> bool {
        (self.left()..=self.right()).contains(&x) && (self.bottom()..=self.top()).contains(&y)
    }

    fn column(&self, x: f32) -> usize {
        let inner = self.xs.get(1..).unwrap_or_default();
        inner
            .partition_point(|&edge| edge < x)
            .min(self.xs.len().saturating_sub(2))
    }

    fn row(&self, y: f32) -> usize {
        let inner = self.ys.get(1..).unwrap_or_default();
        inner
            .partition_point(|&edge| edge > y)
            .min(self.ys.len().saturating_sub(2))
    }

    pub(super) fn extend_up(&mut self, items: &[Item]) {
        let (top, left, right) = (self.top(), self.left(), self.right());
        let above: Vec<Item> = items
            .iter()
            .copied()
            .filter(|item| (left..=right).contains(&item.center_x()) && item.center_y() > top)
            .collect();
        let Some(row) = visual_rows(&above).pop() else {
            return;
        };
        let mut columns: Vec<usize> = row
            .iter()
            .map(|item| self.column(item.center_x()))
            .collect();
        columns.dedup();
        let contained = row.iter().all(|item| {
            self.column(item.span.x + 1.0) == self.column(item.span.x + item.span.width - 1.0)
        });
        if row[0].center_y() - top <= largest_font(&row) * 2.0
            && columns.len() >= 2
            && contained
            && segments(&row, 1.0).len() >= 2
        {
            let ceiling = row
                .iter()
                .map(|item| item.span.y + item.span.font_size)
                .fold(f32::NEG_INFINITY, f32::max);
            self.ys.insert(0, ceiling + 1.0);
        }
    }

    pub(super) fn rows(&self, items: &[Item], shades: &[Shade]) -> Option<Vec<Vec<Cell>>> {
        if self.ys.len() < 2 || self.xs.len() < 2 {
            return None;
        }
        let rows = items.iter().map(|item| self.row(item.center_y()));
        let columns = items.iter().map(|item| self.column(item.center_x()));
        let (top, bottom) = (rows.clone().min()?, rows.max()?);
        let (left, right) = (columns.clone().min()?, columns.max()?);
        Self {
            xs: self.xs[left..=right + 1].to_vec(),
            ys: self.ys[top..=bottom + 1].to_vec(),
            horizontal: self.horizontal.clone(),
            vertical: self.vertical.clone(),
        }
        .layout(items, shades)
    }

    fn layout(&self, items: &[Item], shades: &[Shade]) -> Option<Vec<Vec<Cell>>> {
        let (rows, columns) = (self.ys.len() - 1, self.xs.len() - 1);
        let mut cells: Vec<Vec<Item>> = vec![Vec::new(); rows * columns];
        for item in items {
            cells[self.row(item.center_y()) * columns + self.column(item.center_x())].push(*item);
        }
        let ruled_across =
            |row: usize, x: f32| covered(&self.vertical, x, self.ys[row + 1], self.ys[row]);
        let unruled: Vec<bool> = (0..rows)
            .map(|row| self.xs.iter().all(|&x| !ruled_across(row, x)))
            .collect();
        let crossed = |row: usize, x: f32| {
            items.iter().any(|item| {
                let (left, right) = (x - item.span.x, item.span.x + item.span.width - x);
                self.row(item.center_y()) == row
                    && left.min(right) > (item.span.width * 0.25).max(2.0)
            })
        };
        let crossed_below = |column: usize, y: f32| {
            items.iter().any(|item| {
                self.column(item.center_x()) == column
                    && (item.center_y() - y).abs() < item.span.font_size * 0.4
            })
        };
        let shaded = |x: f32, y: f32| {
            shades.iter().any(|shade| {
                shade.left < x - SNAP
                    && shade.right > x + SNAP
                    && shade.bottom < y - SNAP
                    && shade.top > y + SNAP
            })
        };
        let mut sets = Sets::new(rows * columns);
        for row in 0..rows {
            for column in 0..columns {
                let cell = row * columns + column;
                if column + 1 < columns {
                    let x = self.xs[column + 1];
                    let soft = unruled[row] || !hard(&self.vertical, x);
                    let both = !cells[cell].is_empty() && !cells[cell + 1].is_empty();
                    let middle = f32::midpoint(self.ys[row], self.ys[row + 1]);
                    let separate = ruled_across(row, x)
                        || (both && !crossed(row, x))
                        || (soft && !crossed(row, x) && !shaded(x, middle));
                    if !separate {
                        sets.join(cell, cell + 1);
                    }
                }
                if row + 1 < rows {
                    let y = self.ys[row + 1];
                    let middle = f32::midpoint(self.xs[column], self.xs[column + 1]);
                    let separate =
                        covered(&self.horizontal, y, self.xs[column], self.xs[column + 1])
                            || (!hard(&self.horizontal, y)
                                && !crossed_below(column, y)
                                && !shaded(middle, y));
                    if !separate {
                        sets.join(cell, cell + columns);
                    }
                }
            }
        }
        table(&mut sets, cells, rows, columns, |item| {
            self.row(item.center_y())
        })
    }
}

struct Merged<'a> {
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
    items: Vec<Item<'a>>,
}

fn table(
    sets: &mut Sets,
    mut cells: Vec<Vec<Item>>,
    rows: usize,
    columns: usize,
    row_of: impl Fn(&Item) -> usize,
) -> Option<Vec<Vec<Cell>>> {
    let mut regions: Vec<Merged> = Vec::new();
    for members in sets.groups() {
        let mut items: Vec<Item> = members
            .iter()
            .flat_map(|&index| std::mem::take(&mut cells[index]))
            .collect();
        let groups: Vec<&[usize]> = if items.is_empty() {
            members.chunks(1).collect()
        } else {
            vec![members.as_slice()]
        };
        for group in groups {
            let (top, left, bottom, right) = group.iter().fold(
                (usize::MAX, usize::MAX, 0, 0),
                |(top, left, bottom, right), &index| {
                    let (row, column) = (index / columns, index % columns);
                    (
                        top.min(row),
                        left.min(column),
                        bottom.max(row),
                        right.max(column),
                    )
                },
            );
            if let Some(lines) = one_line_a_row(&items, top, bottom, &row_of) {
                regions.extend(lines.into_iter().zip(top..).map(|(items, row)| Merged {
                    top: row,
                    left,
                    bottom: row,
                    right,
                    items,
                }));
                continue;
            }
            regions.push(Merged {
                top,
                left,
                bottom,
                right,
                items: std::mem::take(&mut items),
            });
        }
    }
    let (mut row_used, mut column_used) = (vec![false; rows], vec![false; columns]);
    for region in regions.iter().filter(|region| !region.items.is_empty()) {
        row_used[region.top] = true;
        column_used[region.left] = true;
    }
    let (row_index, column_index) = (prefix(&row_used), prefix(&column_used));
    if row_index[rows] < 2 || column_index[columns] == 0 {
        return None;
    }
    let mut table: Vec<Vec<Placed>> = Vec::new();
    table.resize_with(row_index[rows], Vec::new);
    for region in regions {
        let colspan = column_index[region.right + 1] - column_index[region.left];
        let rowspan = row_index[region.bottom + 1] - row_index[region.top];
        if colspan > 0 && rowspan > 0 {
            table[row_index[region.top]].push(Placed {
                column: column_index[region.left],
                colspan,
                rowspan,
                items: region.items,
            });
        }
    }
    for row in &mut table {
        row.sort_by_key(|cell| cell.column);
    }
    let cell = |cell: Placed| Cell {
        text: text(&cell.items),
        colspan: cell.colspan,
        rowspan: cell.rowspan,
    };
    let mut table = bands::split(table);
    bands::part(&mut table);
    Some(
        table
            .into_iter()
            .map(|row| row.into_iter().map(cell).collect())
            .collect(),
    )
}

/// The text of a cell beside several ruled rows, parted among them when most rows have one
/// long line of it, as where a form rules only its boxes for the amounts.
fn one_line_a_row<'a>(
    items: &[Item<'a>],
    top: usize,
    bottom: usize,
    row_of: impl Fn(&Item) -> usize,
) -> Option<Vec<Vec<Item<'a>>>> {
    let count = bottom - top + 1;
    if count < MIN_LINED_ROWS || items.len() < count {
        return None;
    }
    let mut rows = vec![Vec::new(); count];
    for item in items {
        rows[row_of(item).clamp(top, bottom) - top].push(*item);
    }
    let extent = |items: &[Item]| {
        let (left, right) = items
            .iter()
            .fold((f32::MAX, f32::MIN), |(left, right), item| {
                (
                    left.min(item.span.x),
                    right.max(item.span.x + item.span.width),
                )
            });
        right - left
    };
    let whole = extent(items);
    let long = |row: &Vec<Item>| {
        let lines = visual_rows(row);
        lines
            .iter()
            .filter(|line| extent(line) * 2.0 > whole)
            .count()
    };
    let single = rows.iter().filter(|row| long(row) == 1).count();
    (single * 5 >= count * 3).then_some(rows)
}

fn prefix(used: &[bool]) -> Vec<usize> {
    let mut counts = vec![0];
    for &flag in used {
        counts.push(counts[counts.len() - 1] + usize::from(flag));
    }
    counts
}

fn crosses(horizontal: &Rule, vertical: &Rule) -> bool {
    vertical.at >= horizontal.start - SNAP
        && vertical.at <= horizontal.end + SNAP
        && horizontal.at >= vertical.start - SNAP
        && horizontal.at <= vertical.end + SNAP
}

fn hard(rules: &[Rule], at: f32) -> bool {
    rules
        .iter()
        .any(|rule| !rule.soft && (rule.at - at).abs() <= SNAP)
}

fn covered(rules: &[Rule], at: f32, from: f32, to: f32) -> bool {
    let length: f32 = rules
        .iter()
        .filter(|rule| (rule.at - at).abs() <= SNAP)
        .map(|rule| (rule.end.min(to) - rule.start.max(from)).max(0.0))
        .sum();
    length >= (to - from) * 0.5
}

fn cluster(values: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut values: Vec<f32> = values.collect();
    values.sort_by(f32::total_cmp);
    let mut centers = Vec::new();
    let mut group: Vec<f32> = Vec::new();
    for value in values {
        if group.last().is_some_and(|&last| value - last > SNAP) {
            centers.push(group.iter().sum::<f32>() / group.len() as f32);
            group.clear();
        }
        group.push(value);
    }
    if !group.is_empty() {
        centers.push(group.iter().sum::<f32>() / group.len() as f32);
    }
    centers
}

struct Sets(Vec<usize>);

impl Sets {
    fn new(len: usize) -> Self {
        Self((0..len).collect())
    }

    fn find(&mut self, mut index: usize) -> usize {
        while self.0[index] != index {
            self.0[index] = self.0[self.0[index]];
            index = self.0[index];
        }
        index
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }

    fn groups(&mut self) -> Vec<Vec<usize>> {
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); self.0.len()];
        for index in 0..self.0.len() {
            let root = self.find(index);
            groups[root].push(index);
        }
        groups.retain(|group| !group.is_empty());
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::Grid;

    #[test]
    fn a_grid_collapsed_to_one_edge_places_everything_in_its_first_cell() {
        for xs in [vec![], vec![100.0]] {
            let grid = Grid {
                xs: xs.clone(),
                ys: xs,
                horizontal: Vec::new(),
                vertical: Vec::new(),
            };
            assert_eq!((grid.column(101.3), grid.row(5.0)), (0, 0));
        }
    }
}
