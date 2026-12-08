use super::paths::Rule;
use super::{Item, Region, SNAP, largest_font, segments, text, visual_rows};
use crate::model::Cell;

/// Runs of tabular text between stacked rules of the same width.
pub(super) fn ruled_regions(horizontal: &[Rule], items: &[Item]) -> Vec<Region> {
    let long: Vec<&Rule> = horizontal
        .iter()
        .filter(|rule| rule.end - rule.start >= 40.0)
        .collect();
    let mut used = vec![false; long.len()];
    let mut regions = Vec::new();
    for index in 0..long.len() {
        if used[index] {
            continue;
        }
        let (left, right) = (long[index].start, long[index].end);
        let mut ys: Vec<f32> = Vec::new();
        for (other, rule) in long.iter().enumerate() {
            if (rule.start - left).abs() <= 2.0 * SNAP && (rule.end - right).abs() <= 2.0 * SNAP {
                used[other] = true;
                ys.push(rule.at);
            }
        }
        ys.sort_by(|a, b| b.total_cmp(a));
        ys.dedup_by(|a, b| (*b - *a).abs() < 1.0);
        let mut run: Vec<f32> = Vec::new();
        for pair in ys.windows(2) {
            let slab = Region {
                left,
                right,
                top: pair[0],
                bottom: pair[1],
                splits: Vec::new(),
            };
            let inside: Vec<Item> = items
                .iter()
                .copied()
                .filter(|item| slab.contains(item))
                .collect();
            if inside.is_empty() {
                continue;
            }
            if caption(&visual_rows(&inside), right - left) {
                regions.extend(region(&run, left, right));
                run.clear();
            } else {
                if run.last() != Some(&pair[0]) {
                    regions.extend(region(&run, left, right));
                    run = vec![pair[0]];
                }
                run.push(pair[1]);
            }
        }
        regions.extend(region(&run, left, right));
    }
    regions
}

/// The region between the first and last of `ys`, with the rest as splits.
fn region(ys: &[f32], left: f32, right: f32) -> Option<Region> {
    match ys {
        [top, splits @ .., bottom] => Some(Region {
            left,
            right,
            top: *top,
            bottom: *bottom,
            splits: splits.to_vec(),
        }),
        _ => None,
    }
}

/// Whether most rows are one run of text across most of `width`, as in a caption.
fn caption(rows: &[Vec<Item>], width: f32) -> bool {
    let wide = rows
        .iter()
        .filter(|row| {
            let segments = segments(row, 0.5);
            segments.len() == 1 && segments[0].1 - segments[0].0 > width * 0.5
        })
        .count();
    wide * 2 > rows.len()
}

/// Columns `first..=last` of a row and the items in them.
struct Placed<'a> {
    first: usize,
    last: usize,
    items: Vec<Item<'a>>,
}

impl Placed<'_> {
    fn within(&self, other: &Self) -> bool {
        other.first <= self.first && self.last <= other.last
    }

    fn apart(&self, other: &Self) -> bool {
        self.last < other.first || self.first > other.last
    }
}

/// A table laid out from text alignment, with `splits` as rules between rows. A line
/// whose first column is empty continues the row above it, and a line that only fills
/// the columns the row above leaves empty joins it.
pub(super) fn stream(items: &[Item], splits: &[f32]) -> Option<Vec<Vec<Cell>>> {
    let rows = visual_rows(items);
    let slab = |row: &[Item]| splits.iter().filter(|&&y| y > row[0].center_y()).count();
    let body: Vec<&Vec<Item>> = rows
        .iter()
        .filter(|row| splits.is_empty() || slab(row) > 0)
        .collect();
    let split: Vec<&Vec<Item>> = body
        .iter()
        .copied()
        .filter(|row| segments(row, 0.5).len() > 1)
        .collect();
    let columns = fold_headers(
        columns(if split.len() >= 2 { &split } else { &body }),
        &rows,
    );
    if columns.len() < 2 || rows.len() < 2 {
        return None;
    }
    let mut table: Vec<(usize, f32, Vec<Placed>)> = Vec::new();
    for row in &rows {
        let cells = place(&columns, row);
        let center = row[0].center_y();
        let font = row[0].span.font_size;
        if let Some((previous_slab, previous_center, previous)) = table.last_mut()
            && *previous_slab == slab(row)
            && *previous_center - center < font * 1.6
            && ((cells.first().is_some_and(|cell| cell.first > 0) && continues(previous, &cells))
                || (previous.first().is_some_and(|cell| cell.first > 0)
                    && disjoint(previous, &cells)))
        {
            for mut cell in cells {
                match previous.iter_mut().find(|other| cell.within(other)) {
                    Some(other) => other.items.append(&mut cell.items),
                    None => previous.push(cell),
                }
            }
            previous.sort_by_key(|cell| cell.first);
            *previous_center = center;
        } else {
            table.push((slab(row), center, cells));
        }
    }
    let empty = || Cell {
        text: String::new(),
        colspan: 1,
        rowspan: 1,
    };
    Some(
        table
            .into_iter()
            .map(|(_, _, cells)| {
                let mut row = Vec::new();
                let mut column = 0;
                for Placed { first, last, items } in cells {
                    row.extend((column..first).map(|_| empty()));
                    row.push(Cell {
                        text: text(&items),
                        colspan: last - first + 1,
                        rowspan: 1,
                    });
                    column = last + 1;
                }
                row.extend((column..columns.len()).map(|_| empty()));
                row
            })
            .collect(),
    )
}

/// Folds a column with text only in the first row into a neighbor with none there,
/// as when a centered header sits beside left-aligned values.
fn fold_headers(mut columns: Vec<(f32, f32)>, rows: &[Vec<Item>]) -> Vec<(f32, f32)> {
    let Some((first, rest)) = rows.split_first() else {
        return columns;
    };
    let occupied = |column: (f32, f32), row: &[Item]| {
        row.iter()
            .any(|item| (column.0..=column.1).contains(&item.center_x()))
    };
    let mut index = 0;
    while index < columns.len() {
        let header_only = occupied(columns[index], first)
            && rest.iter().all(|row| !occupied(columns[index], row));
        let gap = |other: usize| {
            (columns[other].0 - columns[index].1).max(columns[index].0 - columns[other].1)
        };
        let neighbor = [index.checked_sub(1), Some(index + 1)]
            .into_iter()
            .flatten()
            .filter(|&other| {
                header_only
                    && other < columns.len()
                    && !occupied(columns[other], first)
                    && rest.iter().any(|row| occupied(columns[other], row))
            })
            .min_by(|&a, &b| gap(a).total_cmp(&gap(b)));
        if let Some(other) = neighbor {
            let (low, high) = (index.min(other), index.max(other));
            columns[low] = (columns[low].0, columns[high].1);
            columns.remove(high);
            index = low;
        } else {
            index += 1;
        }
    }
    columns
}

/// A row's items grouped into cells; an item that overlaps several columns spans them.
fn place<'a>(columns: &[(f32, f32)], row: &[Item<'a>]) -> Vec<Placed<'a>> {
    let mut cells: Vec<Placed> = Vec::new();
    for item in row {
        let (left, right) = (item.span.x, item.span.x + item.span.width);
        let mut overlapped = columns
            .iter()
            .enumerate()
            .filter(|(_, column)| left < column.1 - 1.0 && right > column.0 + 1.0)
            .map(|(index, _)| index);
        let (first, last) =
            if let (Some(first), Some(last)) = (overlapped.next(), overlapped.next_back()) {
                (first, last)
            } else {
                let center = item.center_x();
                let distance =
                    |column: &(f32, f32)| (column.0 - center).max(center - column.1).max(0.0);
                let nearest = (0..columns.len())
                    .min_by(|&a, &b| distance(&columns[a]).total_cmp(&distance(&columns[b])))
                    .unwrap_or(0);
                (nearest, nearest)
            };
        match cells.last_mut() {
            Some(cell) if first <= cell.last => {
                cell.last = cell.last.max(last);
                cell.items.push(*item);
            }
            _ => cells.push(Placed {
                first,
                last,
                items: vec![*item],
            }),
        }
    }
    cells
}

/// Whether `next` only fills columns that `previous` leaves empty, as a label centered
/// beside a wrapped header does.
fn disjoint(previous: &[Placed], next: &[Placed]) -> bool {
    next.iter()
        .all(|cell| previous.iter().all(|other| cell.apart(other)))
}

/// Whether every cell of `next` fits inside a cell of `previous` or an empty stretch of it.
fn continues(previous: &[Placed], next: &[Placed]) -> bool {
    next.iter().all(|cell| {
        previous
            .iter()
            .all(|other| cell.within(other) || cell.apart(other))
    })
}

/// Column extents from left to right, split at gaps that almost no row crosses.
fn columns(rows: &[&Vec<Item>]) -> Vec<(f32, f32)> {
    let mut edges: Vec<f32> = rows
        .iter()
        .flat_map(|row| row.iter())
        .flat_map(|item| [item.span.x, item.span.x + item.span.width])
        .collect();
    edges.sort_by(f32::total_cmp);
    edges.dedup();
    let allowed = rows.len() / 10;
    let font = rows.iter().map(|row| largest_font(row)).fold(0.0, f32::max);
    let mut columns: Vec<(f32, f32)> = Vec::new();
    for pair in edges.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let crossing = rows
            .iter()
            .filter(|row| {
                row.iter()
                    .any(|item| item.span.x < b - 0.1 && item.span.x + item.span.width > a + 0.1)
            })
            .count();
        let gap = crossing <= allowed && b - a >= font * 0.4;
        match columns.last_mut() {
            Some(last) if !gap && (a - last.1).abs() < 0.01 => last.1 = b,
            _ if gap => {}
            _ => columns.push((a, b)),
        }
    }
    columns
}

/// Whether the text marks a list item, like `•`, `3.` or `b)`.
fn marker(text: &str) -> bool {
    match text.strip_suffix(['.', ')']) {
        Some(label) => {
            !label.is_empty() && label.len() <= 4 && label.chars().all(char::is_alphanumeric)
        }
        None => text.chars().count() == 1 && !text.chars().all(char::is_alphanumeric),
    }
}

/// Whether rows found by alignment alone read as running text, a list, or an equation
/// rather than a table: sparse cells, mostly lowercase starts, no column of short
/// entries, a wordy first column, only wordy columns beside markers, list markers in
/// the first column, or a lone `=`.
pub(super) fn running_text(rows: &[Vec<Cell>]) -> bool {
    let mut columns: Vec<Vec<&str>> = Vec::new();
    let (mut cells, mut filled) = (0, 0);
    for row in rows {
        let mut column = 0;
        for cell in row {
            if columns.len() <= column {
                columns.resize(column + 1, Vec::new());
            }
            cells += cell.colspan;
            if !cell.text.is_empty() {
                filled += cell.colspan;
                columns[column].push(&cell.text);
            }
            column += cell.colspan;
        }
    }
    let words = |column: &[&str]| {
        let count: usize = column
            .iter()
            .map(|text| text.split_whitespace().count())
            .sum();
        count as f32 / column.len().max(1) as f32
    };
    let markers = |column: &[&str]| {
        column
            .iter()
            .all(|text| text.chars().count() <= 3 || text.chars().all(|c| c.is_ascii_digit()))
    };
    let short = |column: &[&str]| {
        let short = column
            .iter()
            .filter(|text| {
                text.contains(|c: char| c.is_ascii_digit()) || text.split_whitespace().count() <= 2
            })
            .count();
        column.len() >= 2 && short * 5 >= column.len() * 3
    };
    let (lowercase, alphabetic) = rows
        .iter()
        .flatten()
        .filter_map(|cell| cell.text.chars().next())
        .filter(|c| c.is_alphabetic())
        .fold((0, 0), |(lower, all), c| {
            (lower + usize::from(c.is_lowercase()), all + 1)
        });
    filled * 5 < cells * 3
        || lowercase * 2 > alphabetic
        || !columns.iter().any(|column| short(column))
        || columns.first().is_some_and(|first| words(first) > 6.0)
        || columns
            .iter()
            .all(|column| words(column) > 4.0 || markers(column))
        || columns
            .first()
            .is_some_and(|first| first.iter().all(|text| marker(text)))
        || rows.iter().flatten().any(|cell| cell.text == "=")
}

/// Rows of text that line up in columns, each block with at most one header row above.
pub(super) fn aligned_blocks<'a>(items: &[Item<'a>]) -> Vec<Vec<Item<'a>>> {
    let rows = visual_rows(items);
    let mut blocks = Vec::new();
    let mut block: Vec<usize> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();
    let mut width = 0.0;
    for (index, row) in rows.iter().enumerate() {
        let near = index > 0
            && rows[index - 1][0].center_y() - row[0].center_y() <= largest_font(row) * 2.5;
        let segments = segments(row, 1.0);
        let extent = segments[segments.len() - 1].1 - segments[0].0;
        if near && segments.len() >= 2 {
            block.append(&mut pending);
            block.push(index);
            width = f32::max(width, extent);
        } else if near && !block.is_empty() && pending.len() < 2 && extent < width * 0.5 {
            pending.push(index);
        } else {
            blocks.extend(finish(&rows, &block));
            block = if segments.len() >= 2 {
                vec![index]
            } else {
                Vec::new()
            };
            pending.clear();
            width = extent;
        }
    }
    blocks.extend(finish(&rows, &block));
    blocks
}

/// A block's items, with the row above when its items fall in separate columns, unless
/// its rows crowd closer than lines of text do, as rotated chart labels do.
fn finish<'a>(rows: &[Vec<Item<'a>>], block: &[usize]) -> Option<Vec<Item<'a>>> {
    let (&first, &last) = (block.first()?, block.last()?);
    let tabular: Vec<&Vec<Item>> = block
        .iter()
        .map(|&index| &rows[index])
        .filter(|row| segments(row, 1.0).len() >= 2)
        .collect();
    if tabular.len() < 2 {
        return None;
    }
    let columns = columns(&tabular);
    let header = first.checked_sub(1).filter(|&above| {
        let font = rows[above][0].span.font_size;
        let cells = place(&columns, &rows[above]);
        rows[above][0].center_y() - rows[first][0].center_y() <= font * 2.5
            && cells.len() >= 2
            && cells.iter().all(|cell| cell.first == cell.last)
    });
    let rows = &rows[header.unwrap_or(first)..=last];
    let crowded = rows.windows(2).any(|pair| {
        pair.iter().all(|row| segments(row, 1.0).len() >= 2)
            && pair[0][0].center_y() - pair[1][0].center_y() < largest_font(&pair[1]) * 0.75
    });
    (!crowded).then(|| rows.iter().flatten().copied().collect())
}
