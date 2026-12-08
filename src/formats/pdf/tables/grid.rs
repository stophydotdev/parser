use super::paths::{Rule, Shade, merge};
use super::{Item, Region, SNAP, segments, text, visual_rows};
use crate::model::Cell;

/// Column edges from left to right and row edges from top to bottom, with the
/// rules that separate neighboring cells.
pub(super) struct Grid {
    xs: Vec<f32>,
    ys: Vec<f32>,
    horizontal: Vec<Rule>,
    vertical: Vec<Rule>,
}

/// Grids of crossing rules, with grids of alternately shaded rows stacked into one.
pub(super) fn grids(rules: &[Rule]) -> Vec<Grid> {
    let horizontal = merge(rules.iter().filter(|rule| rule.horizontal).copied());
    let vertical = merge(rules.iter().filter(|rule| !rule.horizontal).copied());
    let offset = horizontal.len();
    let mut sets = Sets::new(offset + vertical.len());
    for (h, across) in horizontal.iter().enumerate() {
        for (v, down) in vertical.iter().enumerate() {
            if crosses(across, down) {
                sets.join(h, offset + v);
            }
        }
    }
    let mut grids = Vec::new();
    for members in sets.groups() {
        let (hs, vs): (Vec<usize>, Vec<usize>) =
            members.into_iter().partition(|&index| index < offset);
        if hs.len() >= 2 && vs.len() >= 2 {
            grids.push(Grid::new(
                hs.iter().map(|&index| horizontal[index]).collect(),
                vs.iter().map(|&index| vertical[index - offset]).collect(),
            ));
        }
    }
    grids.sort_by(|a, b| b.ys[0].total_cmp(&a.ys[0]));
    let mut stacked: Vec<Grid> = Vec::new();
    for grid in grids {
        match stacked.last_mut() {
            Some(above) if above.stacks_onto(&grid) => {
                let mut horizontal = std::mem::take(&mut above.horizontal);
                let mut vertical = std::mem::take(&mut above.vertical);
                horizontal.extend(grid.horizontal);
                vertical.extend(grid.vertical);
                *above = Grid::new(horizontal, vertical);
            }
            _ => stacked.push(grid),
        }
    }
    stacked
}

impl Grid {
    fn new(horizontal: Vec<Rule>, vertical: Vec<Rule>) -> Self {
        let xs = cluster(
            vertical
                .iter()
                .map(|rule| rule.at)
                .chain(horizontal.iter().flat_map(|rule| [rule.start, rule.end])),
        );
        let mut ys = cluster(
            horizontal
                .iter()
                .map(|rule| rule.at)
                .chain(vertical.iter().flat_map(|rule| [rule.start, rule.end])),
        );
        ys.reverse();
        Self {
            xs,
            ys,
            horizontal,
            vertical,
        }
    }

    /// Whether `below` continues this grid after a gap of about a row with the same
    /// columns, as alternately shaded rows do.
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

    /// Whether the grid lies strictly inside a ruled region, as highlighted rows in a
    /// ruled table do.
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
        self.xs[1..]
            .partition_point(|&edge| edge < x)
            .min(self.xs.len() - 2)
    }

    fn row(&self, y: f32) -> usize {
        self.ys[1..]
            .partition_point(|&edge| edge > y)
            .min(self.ys.len() - 2)
    }

    /// Whether a vertical rule separates columns `column` and `column + 1` in `row`.
    fn ruled_right(&self, row: usize, column: usize) -> bool {
        covered(
            &self.vertical,
            self.xs[column + 1],
            self.ys[row + 1],
            self.ys[row],
        )
    }

    /// Whether a horizontal rule separates rows `row` and `row + 1` in `column`.
    fn ruled_below(&self, row: usize, column: usize) -> bool {
        covered(
            &self.horizontal,
            self.ys[row + 1],
            self.xs[column],
            self.xs[column + 1],
        )
    }

    /// Adds the row just above the grid as a header when its items fall in separate
    /// columns, as when a header sits above the first rule.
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
        let font = row
            .iter()
            .map(|item| item.span.font_size)
            .fold(0.0, f32::max);
        let mut columns: Vec<usize> = row
            .iter()
            .map(|item| self.column(item.center_x()))
            .collect();
        columns.dedup();
        let contained = row.iter().all(|item| {
            self.column(item.span.x + 1.0) == self.column(item.span.x + item.span.width - 1.0)
        });
        if row[0].center_y() - top <= font * 2.0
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

    /// The table the grid holds, trimmed to the rows and columns with text.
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

    /// Joins neighboring cells that no rule separates. Edges drawn only by shaded boxes
    /// separate cells wherever text does not run across them and no box spans them.
    fn layout(&self, items: &[Item], shades: &[Shade]) -> Option<Vec<Vec<Cell>>> {
        let (rows, columns) = (self.ys.len() - 1, self.xs.len() - 1);
        let unruled: Vec<bool> = (0..rows)
            .map(|row| {
                self.xs
                    .iter()
                    .all(|&x| !covered(&self.vertical, x, self.ys[row + 1], self.ys[row]))
            })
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
        let middle = |pair: &[f32]| f32::midpoint(pair[0], pair[1]);
        let mut layout = Layout::new(rows, columns);
        for item in items {
            layout.place(
                self.row(item.center_y()),
                self.column(item.center_x()),
                *item,
            );
        }
        for row in 0..rows {
            for column in 0..columns {
                if column + 1 < columns {
                    let x = self.xs[column + 1];
                    let soft = unruled[row] || !hard(&self.vertical, x);
                    let both = layout.holds(row, column) && layout.holds(row, column + 1);
                    let separate = self.ruled_right(row, column)
                        || (both && !crossed(row, x))
                        || (soft && !crossed(row, x) && !shaded(x, middle(&self.ys[row..row + 2])));
                    if !separate {
                        layout.join((row, column), (row, column + 1));
                    }
                }
                if row + 1 < rows {
                    let y = self.ys[row + 1];
                    let separate = self.ruled_below(row, column)
                        || (!hard(&self.horizontal, y)
                            && !crossed_below(column, y)
                            && !shaded(middle(&self.xs[column..column + 2]), y));
                    if !separate {
                        layout.join((row, column), (row + 1, column));
                    }
                }
            }
        }
        layout.rows()
    }
}

/// Basic grid cells, the merged regions they belong to, and the text in each.
struct Layout<'a> {
    rows: usize,
    columns: usize,
    sets: Sets,
    items: Vec<Vec<Item<'a>>>,
}

/// A merged region's first and last rows and columns, and its text.
struct Merged<'a> {
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
    items: Vec<Item<'a>>,
}

impl<'a> Layout<'a> {
    fn new(rows: usize, columns: usize) -> Self {
        Self {
            rows,
            columns,
            sets: Sets::new(rows * columns),
            items: vec![Vec::new(); rows * columns],
        }
    }

    fn join(&mut self, a: (usize, usize), b: (usize, usize)) {
        self.sets
            .join(a.0 * self.columns + a.1, b.0 * self.columns + b.1);
    }

    fn place(&mut self, row: usize, column: usize, item: Item<'a>) {
        self.items[row * self.columns + column].push(item);
    }

    fn holds(&self, row: usize, column: usize) -> bool {
        !self.items[row * self.columns + column].is_empty()
    }

    /// Rows of merged regions, without rows and columns where no region starts with
    /// text. Regions without text stay single cells.
    fn rows(mut self) -> Option<Vec<Vec<Cell>>> {
        let mut regions: Vec<Merged> = Vec::new();
        for members in self.sets.groups() {
            let at = |index: usize| (index / self.columns, index % self.columns);
            if members.iter().all(|&index| self.items[index].is_empty()) {
                regions.extend(members.into_iter().map(|index| {
                    let (row, column) = at(index);
                    Merged {
                        top: row,
                        left: column,
                        bottom: row,
                        right: column,
                        items: Vec::new(),
                    }
                }));
                continue;
            }
            let mut region = Merged {
                top: usize::MAX,
                left: usize::MAX,
                bottom: 0,
                right: 0,
                items: Vec::new(),
            };
            for index in members {
                let (row, column) = at(index);
                region.top = region.top.min(row);
                region.bottom = region.bottom.max(row);
                region.left = region.left.min(column);
                region.right = region.right.max(column);
                region.items.append(&mut self.items[index]);
            }
            regions.push(region);
        }
        let starts = |count: usize, start: fn(&Merged) -> usize| {
            let used: Vec<bool> = (0..count)
                .map(|index| {
                    regions
                        .iter()
                        .any(|region| start(region) == index && !region.items.is_empty())
                })
                .collect();
            prefix(&used)
        };
        let row_index = starts(self.rows, |region| region.top);
        let column_index = starts(self.columns, |region| region.left);
        if row_index[self.rows] < 2 || column_index[self.columns] == 0 {
            return None;
        }
        let mut cells: Vec<Vec<(usize, Cell)>> = vec![Vec::new(); row_index[self.rows]];
        for region in regions {
            let colspan = column_index[region.right + 1] - column_index[region.left];
            let rowspan = row_index[region.bottom + 1] - row_index[region.top];
            if colspan > 0 && rowspan > 0 {
                cells[row_index[region.top]].push((
                    column_index[region.left],
                    Cell {
                        text: text(&region.items),
                        colspan,
                        rowspan,
                    },
                ));
            }
        }
        Some(
            cells
                .into_iter()
                .map(|mut row| {
                    row.sort_by_key(|(column, _)| *column);
                    row.into_iter().map(|(_, cell)| cell).collect()
                })
                .collect(),
        )
    }
}

/// For each index, how many of the earlier entries are set.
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

/// Whether a stroke, not just a shaded box, draws an edge at `at`.
fn hard(rules: &[Rule], at: f32) -> bool {
    rules
        .iter()
        .any(|rule| !rule.soft && (rule.at - at).abs() <= SNAP)
}

/// Whether rules at `at` cover at least half of `from..to`.
fn covered(rules: &[Rule], at: f32, from: f32, to: f32) -> bool {
    let length: f32 = rules
        .iter()
        .filter(|rule| (rule.at - at).abs() <= SNAP)
        .map(|rule| (rule.end.min(to) - rule.start.max(from)).max(0.0))
        .sum();
    length >= (to - from) * 0.5
}

/// Sorted centers of values that lie within `SNAP` of their neighbors.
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

/// Disjoint sets over `0..len`.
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
