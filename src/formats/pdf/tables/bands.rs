use super::stream::{columns, place as placed};
use super::{Item, text, visual_rows};

/// Lines of numbers below one that is not, from which they are taken for rows.
const MIN_HEADED: usize = 4;
/// Lines of numbers from which their columns are told.
const MIN_PARTED: usize = 3;

/// One cell of a ruled table with its text still in pieces.
pub(super) struct Placed<'a> {
    pub column: usize,
    pub colspan: usize,
    pub rowspan: usize,
    pub items: Vec<Item<'a>>,
}

/// Splits every ruled band that holds several rows, as when rules only part the header from
/// the rows. Rows are told by columns whose every line is a number of its own.
pub(super) fn split(table: Vec<Vec<Placed>>) -> Vec<Vec<Placed>> {
    let mut split: Vec<Vec<Placed>> = Vec::new();
    for band in table {
        let rows = rows(&band);
        if rows.len() < 2 {
            split.push(band);
            continue;
        }
        let first = split.len();
        for (above, row) in split.iter_mut().rev().enumerate() {
            for cell in row.iter_mut().filter(|cell| cell.rowspan > above + 1) {
                cell.rowspan += rows.len() - 1;
            }
        }
        split.extend(rows.iter().map(|_| Vec::new()));
        for cell in band {
            place(cell, &rows, &mut split[first..]);
        }
    }
    split
}

fn place<'a>(cell: Placed<'a>, rows: &[f32], split: &mut [Vec<Placed<'a>>]) {
    if cell.rowspan > 1 {
        let rowspan = cell.rowspan + rows.len() - 1;
        split[0].push(Placed { rowspan, ..cell });
        return;
    }
    let mut parts: Vec<Vec<Item>> = vec![Vec::new(); rows.len()];
    for item in cell.items {
        let below = rows.partition_point(|&y| y > item.center_y());
        let near = [below.saturating_sub(1), below.min(rows.len() - 1)];
        let distance = |row: usize| (rows[row] - item.center_y()).abs();
        let row = if distance(near[1]) < distance(near[0]) {
            near[1]
        } else {
            near[0]
        };
        parts[row].push(item);
    }
    for (row, items) in split.iter_mut().zip(parts) {
        row.push(Placed {
            column: cell.column,
            colspan: cell.colspan,
            rowspan: 1,
            items,
        });
    }
}

/// The heights of the rows in a band from the top, or fewer than two when it is one row.
fn rows(band: &[Placed]) -> Vec<f32> {
    let lines: Vec<Vec<Vec<Item>>> = band
        .iter()
        .filter(|cell| cell.rowspan == 1)
        .map(|cell| visual_rows(&cell.items))
        .collect();
    let numbers: Vec<&Vec<Vec<Item>>> = lines
        .iter()
        .filter(|lines| numeric(lines) || lines.len() > MIN_HEADED && numeric(&lines[1..]))
        .collect();
    let Some(longest) = numbers.iter().max_by_key(|lines| lines.len()) else {
        return Vec::new();
    };
    let aligned = |lines: &Vec<Vec<Item>>| {
        let matched = longest.iter().filter(|row| {
            lines
                .iter()
                .any(|line| (line[0].center_y() - row[0].center_y()).abs() < reach(row))
        });
        matched.count() * 2 >= longest.len()
    };
    if lines.iter().filter(|lines| aligned(lines)).count() < 2 {
        return Vec::new();
    }
    let mut all: Vec<(f32, f32)> = lines
        .iter()
        .flatten()
        .map(|line| (line[0].center_y(), reach(line)))
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.dedup_by(|next, kept| kept.0 - next.0 < kept.1.min(next.1));
    all.into_iter().map(|(y, _)| y).collect()
}

fn numeric(lines: &[Vec<Item>]) -> bool {
    let digits = |line: &Vec<Item>| text(line).contains(|char: char| char.is_ascii_digit());
    lines.len() >= 2 && lines.iter().all(|line| value(&text(line))) && lines.iter().any(digits)
}

/// Parts every column that holds several numbers side by side in all its lines of numbers.
pub(super) fn part(table: &mut [Vec<Placed>]) {
    let count = table
        .iter()
        .flatten()
        .map(|cell| cell.column + cell.colspan)
        .max()
        .unwrap_or(0);
    for column in (0..count).rev() {
        let alone = |cell: &&Placed| cell.column == column && cell.colspan == 1;
        let lines: Vec<&Vec<Item>> = table
            .iter()
            .flatten()
            .filter(alone)
            .map(|cell| &cell.items)
            .filter(|items| {
                items.len() >= 2 && visual_rows(items).len() == 1 && value(&text(items))
            })
            .collect();
        if lines.len() < MIN_PARTED {
            continue;
        }
        let parts = columns(&lines);
        let whole = |line: &&Vec<Item>| {
            let cells = placed(&parts, line);
            cells.len() * 2 > parts.len() && cells.iter().all(|cell| cell.first == cell.last)
        };
        if parts.len() < 2 || !lines.iter().all(whole) {
            continue;
        }
        for row in table.iter_mut() {
            widen(row, column, &parts);
        }
    }
}

/// Makes room for the parts of a column in one row, whose cell is parted when it is a line of
/// numbers and spans them all otherwise.
fn widen(row: &mut Vec<Placed>, column: usize, parts: &[(f32, f32)]) {
    let more = parts.len() - 1;
    let mut cells = Vec::with_capacity(row.len() + more);
    for mut cell in row.drain(..) {
        let fits = cell.colspan == 1
            && cell.column == column
            && cell.rowspan == 1
            && value(&text(&cell.items))
            && placed(parts, &cell.items)
                .iter()
                .all(|part| part.first == part.last);
        if cell.column > column {
            cell.column += more;
        } else if fits {
            let mut items = vec![Vec::new(); parts.len()];
            for part in placed(parts, &cell.items) {
                items[part.first].extend(part.items);
            }
            cells.extend(
                items
                    .into_iter()
                    .zip(column..)
                    .map(|(items, column)| Placed {
                        column,
                        colspan: 1,
                        rowspan: 1,
                        items,
                    }),
            );
            continue;
        } else if cell.column + cell.colspan > column {
            cell.colspan += more;
        }
        cells.push(cell);
    }
    *row = cells;
}

fn reach(line: &[Item]) -> f32 {
    line[0].span.font_size * 0.5
}

/// Whether text is a number, with its sign, unit or note mark, or a mark for a missing one.
pub(super) fn value(text: &str) -> bool {
    let letters = text.chars().filter(|char| char.is_alphabetic()).count();
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let missing = ["-", "–", "—", "−", "...", "…", "n.a.", "N/A", "n/a", "*"];
    digits > 0 && letters <= 2 && letters <= digits || missing.contains(&text.trim())
}
