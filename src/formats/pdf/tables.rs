mod aligned;
mod boxes;
mod grid;
mod paths;
mod ruled;
mod stream;

pub(super) use paths::{Drawing, drawing};

use super::lines::Line;
use super::page::Span;
use crate::model::Cell;

/// A table that replaces some of a page's lines.
#[derive(Debug)]
pub(super) struct Table {
    /// The line the table goes before.
    pub at: usize,
    /// Indices of the replaced lines, in ascending order.
    pub lines: Vec<usize>,
    pub rows: Vec<Vec<Cell>>,
}

/// How far apart two strokes or edges can be and still count as one.
const SNAP: f32 = 3.0;

/// Finds tables among a page's lines: grids of rules first, then text between stacked
/// rules of the same width, then text that lines up in columns on its own.
pub(super) fn detect(lines: &[Line], drawing: &Drawing) -> Vec<Table> {
    let items: Vec<Item> = lines.iter().enumerate().flat_map(items).collect();
    let horizontal = paths::merge(drawing.horizontal.clone());
    let regions: Vec<Region> = ruled::ruled_regions(&horizontal, &items)
        .into_iter()
        .filter(|region| !region.chart(&items, &drawing.shades))
        .collect();
    let mut found = Found {
        lines,
        items: &items,
        claimed: vec![false; lines.len()],
        tables: Vec::new(),
    };
    for mut grid in grid::grids(drawing.ruling(&items)) {
        if regions.iter().any(|region| grid.within(region)) {
            continue;
        }
        grid.extend_up(&items);
        found.claim(
            &grid.area(),
            |item| grid.contains(item.center_x(), item.center_y()),
            |inside| grid.rows(inside, &drawing.shades),
        );
    }
    for region in &regions {
        found.claim(
            region,
            |item| region.contains(item),
            |inside| {
                stream::stream(inside, &region.splits)
                    .filter(|rows| rows.len() >= 3 || !region.splits.is_empty())
            },
        );
    }
    let free: Vec<Item> = items
        .iter()
        .copied()
        .filter(|item| !found.claimed[item.line])
        .collect();
    for block in aligned::aligned_blocks(&free) {
        let region = Region::around(&block.items);
        let crossing = horizontal
            .iter()
            .filter(|rule| {
                rule.start < region.right
                    && rule.end > region.left
                    && (region.bottom..=region.top).contains(&rule.at)
            })
            .map(|rule| rule.at);
        if region.bars(&items, &drawing.shades, 20.0) || region.pierced(&items, crossing) >= 2 {
            continue;
        }
        found.claim(
            &region,
            |item| region.contains(item),
            |inside| {
                stream::stream(inside, block.header_split.as_slice()).filter(|rows| {
                    (rows.len() >= 4 || block.header_split.is_some() && rows.len() == 2)
                        && !stream::running_text(rows)
                })
            },
        );
    }
    if found.tables.is_empty()
        && let Some(table) = &drawing.boxed_table
    {
        let area = table.area();
        found.claim(
            &area,
            |item| area.contains(item),
            |inside| table.rows(inside),
        );
    }
    let mut tables = found.tables;
    tables.sort_by_key(|table| table.at);
    tables
}

/// Tables found so far and the lines they took.
struct Found<'a> {
    lines: &'a [Line],
    items: &'a [Item<'a>],
    claimed: Vec<bool>,
    tables: Vec<Table>,
}

impl Found<'_> {
    /// Lays out the unclaimed lines mostly inside `area` and keeps the table, unless it
    /// reads as a table of contents.
    fn claim(
        &mut self,
        area: &Region,
        inside: impl Fn(&Item) -> bool,
        layout: impl FnOnce(&[Item]) -> Option<Vec<Vec<Cell>>>,
    ) {
        let owned: Vec<usize> = self
            .items
            .chunk_by(|a, b| a.line == b.line)
            .filter(|spans| {
                !self.claimed[spans[0].line]
                    && spans.iter().filter(|item| inside(item)).count() * 2 > spans.len()
            })
            .map(|spans| spans[0].line)
            .collect();
        let items: Vec<Item> = self
            .items
            .iter()
            .copied()
            .filter(|item| owned.binary_search(&item.line).is_ok() && inside(item))
            .collect();
        let Some(rows) = layout(&items).filter(|rows| !contents(rows)) else {
            return;
        };
        for &line in &owned {
            self.claimed[line] = true;
        }
        let first = owned.first().copied().unwrap_or(0);
        let at = (0..first)
            .find(|&index| area.over(&self.lines[index]))
            .unwrap_or(first);
        self.tables.push(Table {
            at,
            lines: owned,
            rows,
        });
    }
}

/// A span with its line and the spacing its line put before it.
#[derive(Clone, Copy)]
struct Item<'a> {
    line: usize,
    /// Position of the span within its line.
    index: usize,
    /// The line has a space before this span.
    space: bool,
    span: &'a Span,
}

impl Item<'_> {
    fn center_x(&self) -> f32 {
        self.span.x + self.span.width / 2.0
    }

    fn center_y(&self) -> f32 {
        self.span.y + self.span.font_size * 0.3
    }
}

/// A line's spans with the spacing the line put between them.
fn items((line, spans): (usize, &Line)) -> impl Iterator<Item = Item<'_>> {
    let mut offset = 0;
    spans.spans.iter().enumerate().map(move |(index, span)| {
        let space = spans
            .text
            .get(offset..)
            .is_some_and(|rest| rest.starts_with(' '));
        offset += usize::from(space) + span.text.len();
        Item {
            line,
            index,
            space,
            span,
        }
    })
}

/// The text of a cell's items, line by line.
fn text(items: &[Item]) -> String {
    let mut text = String::new();
    for row in visual_rows(items) {
        let mut previous: Option<&Item> = None;
        for item in &row {
            let space = match previous {
                Some(last) if last.line == item.line && last.index + 1 == item.index => item.space,
                Some(last) => {
                    item.span.x - (last.span.x + last.span.width) > last.span.font_size * 0.1
                }
                None => !text.is_empty(),
            };
            if space {
                text.push(' ');
            }
            text.push_str(&item.span.text);
            previous = Some(item);
        }
    }
    text
}

/// Items grouped into visual lines from top to bottom, each sorted left to right.
fn visual_rows<'a>(items: &[Item<'a>]) -> Vec<Vec<Item<'a>>> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| b.center_y().total_cmp(&a.center_y()));
    let mut rows: Vec<Vec<Item>> = Vec::new();
    for item in sorted {
        match rows.last_mut() {
            Some(row)
                if (row[0].center_y() - item.center_y()).abs()
                    < row[0].span.font_size.max(item.span.font_size) * 0.5 =>
            {
                row.push(item);
            }
            _ => rows.push(vec![item]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.span.x.total_cmp(&b.span.x));
    }
    rows
}

/// The largest font size among the items.
fn largest_font(items: &[Item]) -> f32 {
    items
        .iter()
        .map(|item| item.span.font_size)
        .fold(0.0, f32::max)
}

/// Horizontal extents of a row's runs of text, split where the gap is at least `gap` ems.
fn segments(row: &[Item], gap: f32) -> Vec<(f32, f32)> {
    let mut segments: Vec<(f32, f32)> = Vec::new();
    for item in row {
        let (left, right) = (item.span.x, item.span.x + item.span.width);
        match segments.last_mut() {
            Some(last) if left - last.1 < item.span.font_size * gap => last.1 = last.1.max(right),
            _ => segments.push((left, right)),
        }
    }
    segments
}

/// Whether the rows read as a table of contents: titles followed by ascending page numbers.
fn contents(rows: &[Vec<Cell>]) -> bool {
    let mut previous = 0;
    rows.len() >= 3
        && rows.iter().all(|row| row.len() >= 2)
        && rows
            .iter()
            .filter_map(|row| row.last())
            .filter(|cell| !cell.text.is_empty())
            .all(|cell| match cell.text.parse::<u32>() {
                Ok(page) => {
                    let ascending = page >= previous && page < 1000;
                    previous = page;
                    ascending
                }
                Err(_) => cell.text.chars().all(|c| "ivxlc".contains(c)),
            })
}

/// An area of the page, with the rules that split it into slabs from top to bottom.
struct Region {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    splits: Vec<f32>,
}

impl Region {
    fn around(items: &[Item]) -> Self {
        let mut region = Self {
            left: f32::INFINITY,
            right: f32::NEG_INFINITY,
            top: f32::NEG_INFINITY,
            bottom: f32::INFINITY,
            splits: Vec::new(),
        };
        for item in items {
            region.left = region.left.min(item.span.x);
            region.right = region.right.max(item.span.x + item.span.width);
            region.top = region.top.max(item.center_y() + 0.5);
            region.bottom = region.bottom.min(item.center_y() - 0.5);
        }
        region
    }

    fn contains(&self, item: &Item) -> bool {
        (self.left - SNAP..=self.right + SNAP).contains(&item.center_x())
            && (self.bottom..=self.top).contains(&item.center_y())
    }

    /// Whether labels sit on the region's rules, as on chart gridlines, or it holds bars.
    fn chart(&self, items: &[Item], shades: &[paths::Shade]) -> bool {
        let rules = std::iter::once(self.top)
            .chain(self.splits.iter().copied())
            .chain(std::iter::once(self.bottom));
        self.pierced(items, rules) >= 2 || self.bars(items, shades, 0.0)
    }

    /// How many of the horizontal rules at `ys` run through text.
    fn pierced(&self, items: &[Item], ys: impl Iterator<Item = f32>) -> usize {
        let across = |item: &&Item| (self.left..=self.right).contains(&item.center_x());
        ys.filter(|&y| {
            items
                .iter()
                .filter(across)
                .any(|item| (item.center_y() - y).abs() < item.span.font_size * 0.4)
        })
        .count()
    }

    /// Whether a shaded box without text, like a chart bar, lies within `margin` of the region.
    fn bars(&self, items: &[Item], shades: &[paths::Shade], margin: f32) -> bool {
        shades.iter().any(|shade| {
            (self.left..=self.right).contains(&f32::midpoint(shade.left, shade.right))
                && shade.bottom <= self.top + margin
                && shade.top >= self.bottom - margin
                && !items
                    .iter()
                    .any(|item| shade.contains(item.center_x(), item.center_y()))
        })
    }

    /// Whether the line lies below the region and beside it, so the region reads first.
    fn over(&self, line: &Line) -> bool {
        line.spans
            .iter()
            .all(|span| span.y + span.font_size * 0.3 < self.bottom)
            && line
                .spans
                .iter()
                .any(|span| span.x < self.right && span.x + span.width > self.left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line at baseline `y` of `(text, x)` spans, five points wide per character.
    fn line(y: f32, spans: &[(&str, f32)]) -> Line {
        Line {
            spans: spans
                .iter()
                .map(|&(text, x)| Span {
                    text: text.to_owned(),
                    x,
                    y,
                    width: text.len() as f32 * 5.0,
                    font_size: 10.0,
                    bold: false,
                })
                .collect(),
            text: spans
                .iter()
                .map(|(text, _)| *text)
                .collect::<Vec<_>>()
                .join(" "),
            breaks: false,
        }
    }

    fn cells(table: &Table) -> Vec<Vec<(&str, usize, usize)>> {
        table
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| (cell.text.as_str(), cell.colspan, cell.rowspan))
                    .collect()
            })
            .collect()
    }

    fn row<'a>(texts: &[&'a str]) -> Vec<(&'a str, usize, usize)> {
        texts.iter().map(|&text| (text, 1, 1)).collect()
    }

    #[test]
    fn ruled_grid_keeps_a_header_cell_that_spans_columns() {
        let lines = [
            line(287.0, &[("Name", 10.0), ("Results", 180.0)]),
            line(267.0, &[("a", 10.0), ("1", 110.0), ("2", 210.0)]),
            line(247.0, &[("b", 10.0), ("3", 110.0), ("4", 210.0)]),
        ];
        let drawing = Drawing::from_segments(&[
            [0.0, 300.0, 300.0, 300.0],
            [0.0, 280.0, 300.0, 280.0],
            [0.0, 260.0, 300.0, 260.0],
            [0.0, 240.0, 300.0, 240.0],
            [0.0, 240.0, 0.0, 300.0],
            [100.0, 240.0, 100.0, 300.0],
            [200.0, 240.0, 200.0, 280.0],
            [300.0, 240.0, 300.0, 300.0],
        ]);
        let tables = detect(&lines, &drawing);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].lines, [0, 1, 2]);
        assert_eq!(
            cells(&tables[0]),
            [
                vec![("Name", 1, 1), ("Results", 2, 1)],
                row(&["a", "1", "2"]),
                row(&["b", "3", "4"]),
            ]
        );
    }

    #[test]
    fn text_between_rules_becomes_a_table_placed_before_text_read_ahead_of_it() {
        let lines = [
            line(100.0, &[("A paragraph below the table.", 10.0)]),
            line(287.0, &[("Model", 10.0), ("Score", 110.0), ("Size", 210.0)]),
            line(267.0, &[("A", 10.0), ("1.0", 110.0), ("7B", 210.0)]),
            line(247.0, &[("B", 10.0), ("2.0", 110.0), ("13B", 210.0)]),
            line(227.0, &[("C", 10.0), ("3.0", 110.0), ("70B", 210.0)]),
        ];
        let drawing = Drawing::from_segments(&[
            [0.0, 300.0, 300.0, 300.0],
            [0.0, 280.0, 300.0, 280.0],
            [0.0, 220.0, 300.0, 220.0],
        ]);
        let tables = detect(&lines, &drawing);
        assert_eq!(tables.len(), 1);
        assert_eq!(
            (tables[0].at, tables[0].lines.as_slice()),
            (0, [1, 2, 3, 4].as_slice())
        );
        assert_eq!(
            cells(&tables[0]),
            [
                row(&["Model", "Score", "Size"]),
                row(&["A", "1.0", "7B"]),
                row(&["B", "2.0", "13B"]),
                row(&["C", "3.0", "70B"]),
            ]
        );
    }

    #[test]
    fn aligned_columns_become_a_table_and_wrapped_cells_join() {
        let lines = [
            line(300.0, &[("Year", 10.0), ("Rate", 110.0), ("Note", 210.0)]),
            line(285.0, &[("2019", 10.0), ("4.5%", 110.0), ("Stable", 210.0)]),
            line(
                270.0,
                &[("2020", 10.0), ("3.1%", 110.0), ("Fell in", 210.0)],
            ),
            line(258.0, &[("spring", 210.0)]),
            line(243.0, &[("2021", 10.0), ("5.0%", 110.0), ("Rose", 210.0)]),
        ];
        let tables = detect(&lines, &Drawing::default());
        assert_eq!(tables.len(), 1);
        assert_eq!(
            cells(&tables[0]),
            [
                row(&["Year", "Rate", "Note"]),
                row(&["2019", "4.5%", "Stable"]),
                row(&["2020", "3.1%", "Fell in spring"]),
                row(&["2021", "5.0%", "Rose"]),
            ]
        );
    }

    #[test]
    fn two_columns_of_prose_are_not_a_table() {
        let lines: Vec<Line> = (0..8)
            .map(|index| {
                line(
                    300.0 - index as f32 * 12.0,
                    &[
                        ("words that run on across the column", 10.0),
                        ("and more words in the other column", 310.0),
                    ],
                )
            })
            .collect();
        assert!(detect(&lines, &Drawing::default()).is_empty());
    }

    #[test]
    fn page_numbers_after_titles_are_contents_not_a_table() {
        let lines = [
            line(300.0, &[("Introduction", 10.0), ("1", 280.0)]),
            line(285.0, &[("Methods", 10.0), ("7", 280.0)]),
            line(270.0, &[("Results", 10.0), ("15", 280.0)]),
            line(255.0, &[("Discussion", 10.0), ("31", 280.0)]),
        ];
        assert!(detect(&lines, &Drawing::default()).is_empty());
    }
}
