use super::Span;

/// Gaps narrower than this many ems never separate columns.
const GUTTER_EMS: f32 = 0.9;
/// How many times a region may be divided before its rows are read as they are. Real
/// layouts nest a few levels deep; a split that leaves a region whole would otherwise
/// recurse until the stack overflows.
const MAX_DEPTH: usize = 64;

/// Puts a page's spans in reading order.
pub(super) fn reading_order(spans: Vec<Span>) -> Vec<Span> {
    let mut rows = rows(&spans, (0..spans.len()).collect());
    let em = median_font_size(&spans, &rows.concat());
    let apart = |above: &[usize], below: &[usize]| {
        let bottom = above.iter().map(|&id| spans[id].y).fold(f32::MAX, f32::min);
        let top = below
            .iter()
            .map(|&id| spans[id].top())
            .fold(f32::MIN, f32::max);
        bottom - top > em
    };
    let header = (rows.len() > 2 && apart(&rows[0], &rows[1])).then(|| rows.remove(0));
    let footer = (rows.len() > 2 && apart(&rows[rows.len() - 2], &rows[rows.len() - 1]))
        .then(|| rows.pop())
        .flatten();
    let mut order = header.unwrap_or_default();
    region(&spans, rows.concat(), &mut order, 0);
    order.extend(footer.into_iter().flatten());
    let mut spans: Vec<Option<Span>> = spans.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| spans[index].take())
        .collect()
}

/// Orders a region. Columns on either side of a gutter are read one after the
/// other, the rows of a table top to bottom, and the cells of a row in turn.
fn region(spans: &[Span], ids: Vec<usize>, order: &mut Vec<usize>, depth: usize) {
    if ids.len() > 1 && depth < MAX_DEPTH {
        let em = median_font_size(spans, &ids);
        let mut cells = None;
        let mut table = false;
        for split in gutters(spans, &ids, em) {
            let sides = Sides::new(spans, &ids, split);
            match sides.layout(spans, em) {
                Some(Layout::Columns) => {
                    for section in sides.sections(spans) {
                        region(spans, section, order, depth + 1);
                    }
                    return;
                }
                Some(Layout::Cells { anchor }) if cells.is_none() => cells = Some((sides, anchor)),
                Some(Layout::Table) => table = true,
                _ => {}
            }
        }
        let parts = split_at_gaps(spans, &ids, em, table).or_else(|| {
            let (sides, anchor) = cells?;
            Some(
                anchor
                    .and_then(|anchor| split_at_rows(spans, &ids, sides.side(anchor)))
                    .unwrap_or_else(|| sides.sections(spans)),
            )
        });
        if let Some(parts) = parts {
            for part in parts {
                region(spans, part, order, depth + 1);
            }
            return;
        }
    }
    for row in rows(spans, ids) {
        order.extend(row);
    }
}

/// The font size of the median character.
fn median_font_size(spans: &[Span], ids: &[usize]) -> f32 {
    let mut sizes: Vec<(f32, usize)> = ids
        .iter()
        .map(|&id| (spans[id].font_size, spans[id].text.len()))
        .collect();
    sizes.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut remaining = sizes.iter().map(|&(_, length)| length).sum::<usize>() / 2;
    let median = sizes
        .iter()
        .find(|&&(_, length)| {
            let past = length > remaining;
            remaining = remaining.saturating_sub(length);
            past
        })
        .map_or(1.0, |&(size, _)| size);
    median.max(1.0)
}

/// Up to four candidate column boundaries, widest gutter first. A gutter is a
/// vertical strip at least `GUTTER_EMS` wide that few spans cross.
fn gutters(spans: &[Span], ids: &[usize], em: f32) -> Vec<f32> {
    let mut edges: Vec<(f32, f32)> = ids
        .iter()
        .flat_map(|&id| {
            let span = &spans[id];
            [(span.x, span.font_size), (span.right(), -span.font_size)]
        })
        .collect();
    edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut coverage = 0.0;
    let mut peak: f32 = 0.0;
    for &(_, change) in &edges {
        coverage += change;
        peak = peak.max(coverage);
    }
    let limit = peak * 0.15;
    let mut found: Vec<(f32, f32)> = Vec::new();
    let mut coverage = 0.0;
    let mut start = None;
    let mut valley = (0.0, 0.0, 0.0);
    for pair in edges.windows(2) {
        let (x, change) = pair[0];
        let next = pair[1].0;
        coverage += change;
        if next <= x {
            continue;
        }
        if coverage <= limit {
            let lower = coverage < valley.0 - 0.01;
            let wider = coverage < valley.0 + 0.01 && next - x > valley.2 - valley.1;
            if start.is_none() || lower || wider {
                valley = (coverage, x, next);
            }
            start.get_or_insert(x);
        } else if let Some(start) = start.take()
            && x - start >= GUTTER_EMS * em
        {
            found.push((x - start, f32::midpoint(valley.1, valley.2)));
        }
    }
    found.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(4).map(|(_, split)| split).collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Layout {
    /// Text columns, read one after the other.
    Columns,
    /// Table cells that each hold a few lines, read in turn once the region
    /// is down to a single table row. Each row of the `anchor` side, if any,
    /// starts a table row.
    Cells { anchor: Option<Side> },
    /// Table rows of one line each, read across.
    Table,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Side {
    Left,
    Right,
}

/// A region divided at a gutter.
struct Sides {
    left: Vec<usize>,
    right: Vec<usize>,
    /// Spans that run across the gutter.
    crossing: Vec<usize>,
}

impl Sides {
    fn new(spans: &[Span], ids: &[usize], split: f32) -> Self {
        let mut sides = Self {
            left: Vec::new(),
            right: Vec::new(),
            crossing: Vec::new(),
        };
        for &id in ids {
            let span = &spans[id];
            if span.x < split && span.right() > split {
                sides.crossing.push(id);
            } else if span.x + span.width / 2.0 < split {
                sides.left.push(id);
            } else {
                sides.right.push(id);
            }
        }
        sides
    }

    fn side(&self, side: Side) -> &[usize] {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }

    fn layout(&self, spans: &[Span], em: f32) -> Option<Layout> {
        if self.left.is_empty() || self.right.is_empty() {
            return None;
        }
        if prose(spans, &self.left, em, true) && prose(spans, &self.right, em, false) {
            return Some(Layout::Columns);
        }
        Some(
            match (
                aligned(spans, &self.left, &self.right),
                aligned(spans, &self.right, &self.left),
            ) {
                (true, true)
                    if !(flowing(spans, &self.left, em, true)
                        && flowing(spans, &self.right, em, false)) =>
                {
                    Layout::Table
                }
                (true, true) => Layout::Cells { anchor: None },
                (true, false) => Layout::Cells {
                    anchor: Some(Side::Left),
                },
                (false, true) => Layout::Cells {
                    anchor: Some(Side::Right),
                },
                (false, false) => Layout::Columns,
            },
        )
    }

    /// The left and right columns in turn, interrupted by bands of crossing
    /// spans, with notes at the foot of the columns read last.
    fn sections(mut self, spans: &[Span]) -> Vec<Vec<usize>> {
        let mut bands: Vec<(f32, f32)> = Vec::new();
        self.crossing
            .sort_unstable_by(|&a, &b| spans[b].top().total_cmp(&spans[a].top()));
        for &id in &self.crossing {
            let span = &spans[id];
            match bands.last_mut() {
                Some(band) if span.top() >= band.0 => band.0 = band.0.min(span.y),
                _ => bands.push((span.y, span.top())),
            }
        }
        let mut sections = vec![Vec::new(); bands.len() * 3 + 2];
        for &id in &self.crossing {
            let middle = spans[id].middle();
            let band = bands.iter().position(|band| middle >= band.0).unwrap_or(0);
            sections[band * 3 + 2].push(id);
        }
        for (side, ids) in [(0, &self.left), (1, &self.right)] {
            for &id in ids {
                let middle = spans[id].middle();
                let above = bands.iter().take_while(|band| band.0 > middle).count();
                match bands.get(above) {
                    Some(band) if middle <= band.1 => sections[above * 3 + 2].push(id),
                    _ => sections[above * 3 + side].push(id),
                }
            }
        }
        let mut notes = Vec::new();
        for column in &mut sections[bands.len() * 3..] {
            if let Some((body, foot)) = footnotes(spans, column) {
                *column = body;
                notes.push(foot);
            }
        }
        sections.extend(notes);
        sections.retain(|section| !section.is_empty());
        sections
    }
}

/// Splits trailing rows set smaller than the rest of a column, such as notes
/// at the foot of the page.
fn footnotes(spans: &[Span], ids: &[usize]) -> Option<(Vec<usize>, Vec<usize>)> {
    if ids.is_empty() {
        return None;
    }
    let body = median_font_size(spans, ids);
    let mut rows = rows(spans, ids.to_vec());
    let small = rows
        .iter()
        .rev()
        .take_while(|row| row.iter().all(|&id| spans[id].font_size < 0.9 * body))
        .count();
    if small == 0 || small == rows.len() {
        return None;
    }
    let notes = rows.split_off(rows.len() - small);
    Some((rows.concat(), notes.concat()))
}

/// Most rows of a prose column hold one long run of text beside the gutter.
fn prose(spans: &[Span], ids: &[usize], em: f32, gutter_on_right: bool) -> bool {
    let widths: Vec<f32> = rows(spans, ids.to_vec())
        .iter()
        .map(|row| {
            let (left, right) = extent(spans, beside_gutter(spans, row, em, gutter_on_right));
            right - left
        })
        .collect();
    let column = widths.iter().copied().fold(0.0, f32::max);
    let full = widths
        .iter()
        .filter(|&&width| width >= 0.6 * column)
        .count();
    column >= 10.0 * em && full as f32 >= 0.5 * widths.len() as f32
}

/// The spans of a row nearest the gutter, up to the first gap a gutter could
/// fill.
fn beside_gutter<'a>(
    spans: &[Span],
    row: &'a [usize],
    em: f32,
    gutter_on_right: bool,
) -> &'a [usize] {
    let mut runs = row.chunk_by(|&a, &b| spans[b].x - spans[a].right() < GUTTER_EMS * em);
    let run = if gutter_on_right {
        runs.next_back()
    } else {
        runs.next()
    };
    run.unwrap_or_default()
}

/// Text wraps from row to row: most rows beside the gutter go on in lowercase.
fn flowing(spans: &[Span], ids: &[usize], em: f32, gutter_on_right: bool) -> bool {
    let rows = rows(spans, ids.to_vec());
    let continued = rows
        .iter()
        .skip(1)
        .filter(|row| {
            let run = beside_gutter(spans, row, em, gutter_on_right);
            run.first()
                .and_then(|&id| spans[id].text.trim_start().chars().next())
                .is_some_and(char::is_lowercase)
        })
        .count();
    rows.len() > 1 && continued * 2 >= rows.len() - 1
}

/// At least half the rows of `ids` share a baseline with a row of `others`.
fn aligned(spans: &[Span], ids: &[usize], others: &[usize]) -> bool {
    let baselines = |ids: &[usize]| -> Vec<(f32, f32)> {
        rows(spans, ids.to_vec())
            .iter()
            .map(|row| (spans[row[0]].y, spans[row[0]].font_size))
            .collect()
    };
    let rows = baselines(ids);
    let mut others = baselines(others);
    others.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let matched = rows
        .iter()
        .filter(|&&(y, size)| {
            let reach = 0.15 * size;
            let start = others.partition_point(|&(other, _)| other < y - reach);
            others[start..]
                .iter()
                .take_while(|&&(other, _)| other <= y + reach)
                .any(|&(other, other_size)| (y - other).abs() <= 0.15 * size.min(other_size))
        })
        .count();
    matched * 2 >= rows.len()
}

fn extent(spans: &[Span], ids: &[usize]) -> (f32, f32) {
    ids.iter().fold((f32::MAX, f32::MIN), |(left, right), &id| {
        (left.min(spans[id].x), right.max(spans[id].right()))
    })
}

/// Splits a table into its rows, each starting with a row of `anchor`, where
/// lines on the other side fall between two anchor rows.
fn split_at_rows(spans: &[Span], ids: &[usize], anchor: &[usize]) -> Option<Vec<Vec<usize>>> {
    let mut middles: Vec<f32> = ids.iter().map(|&id| spans[id].middle()).collect();
    middles.sort_unstable_by(f32::total_cmp);
    let cuts: Vec<f32> = rows(spans, anchor.to_vec())
        .windows(2)
        .filter_map(|pair| {
            let bottom = pair[0]
                .iter()
                .map(|&id| spans[id].y)
                .fold(f32::MAX, f32::min);
            let top = pair[1]
                .iter()
                .map(|&id| spans[id].top())
                .fold(f32::MIN, f32::max);
            let between = middles.partition_point(|&middle| middle < top);
            middles
                .get(between)
                .is_some_and(|&middle| middle < bottom)
                .then(|| {
                    pair[1]
                        .iter()
                        .map(|&id| spans[id].top() + 0.25 * spans[id].font_size)
                        .fold(f32::MIN, f32::max)
                })
        })
        .collect();
    let mut parts = vec![Vec::new(); cuts.len() + 1];
    for &id in ids {
        let middle = spans[id].middle();
        parts[cuts.partition_point(|&cut| cut >= middle)].push(id);
    }
    parts.retain(|part| !part.is_empty());
    (parts.len() > 1).then_some(parts)
}

/// Splits a region at its widest horizontal gap taller than `least`. In a
/// table, it also splits at every gap as wide, such as between evenly spaced
/// rows, rather than one row at a time.
fn split_at_gaps(
    spans: &[Span],
    ids: &[usize],
    least: f32,
    table: bool,
) -> Option<Vec<Vec<usize>>> {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable_by(|&a, &b| spans[b].top().total_cmp(&spans[a].top()));
    let mut bottom = f32::MAX;
    let mut gaps = Vec::new();
    for (index, &id) in sorted.iter().enumerate() {
        let span = &spans[id];
        let gap = bottom - span.top();
        if index > 0 && gap > least {
            gaps.push((gap, index));
        }
        bottom = bottom.min(span.y);
    }
    let widest = gaps.iter().map(|&(gap, _)| gap).fold(0.0, f32::max);
    let cuts: Vec<usize> = if table {
        gaps.iter()
            .filter(|&&(gap, _)| gap >= widest - 0.1 * least)
            .map(|&(_, index)| index)
            .collect()
    } else {
        gaps.iter()
            .find(|&&(gap, _)| gap >= widest)
            .map(|&(_, index)| index)
            .into_iter()
            .collect()
    };
    let mut parts: Vec<Vec<usize>> = cuts
        .iter()
        .rev()
        .map(|&index| sorted.split_off(index))
        .collect();
    if parts.is_empty() {
        return None;
    }
    parts.push(sorted);
    parts.reverse();
    Some(parts)
}

/// Groups spans into rows top to bottom, each row left to right. Spans share a
/// row when their text heights overlap by at least half.
fn rows(spans: &[Span], mut ids: Vec<usize>) -> Vec<Vec<usize>> {
    ids.sort_unstable_by(|&a, &b| {
        spans[b]
            .y
            .total_cmp(&spans[a].y)
            .then(spans[a].x.total_cmp(&spans[b].x))
    });
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut reference = (0.0, 0.0);
    for id in ids {
        let span = &spans[id];
        let overlap = span.top().min(reference.1) - span.y.max(reference.0);
        let height = span.font_size.min(reference.1 - reference.0);
        match rows.last_mut() {
            Some(row) if overlap >= 0.5 * height => row.push(id),
            _ => {
                reference = (span.y, span.top());
                rows.push(vec![id]);
            }
        }
    }
    for row in &mut rows {
        row.sort_unstable_by(|&a, &b| spans[a].x.total_cmp(&spans[b].x));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, x: f32, y: f32, width: f32, font_size: f32) -> Span {
        Span {
            text: text.to_owned(),
            x,
            y,
            width,
            font_size,
            bold: false,
        }
    }

    fn texts(spans: Vec<Span>) -> Vec<String> {
        spans.into_iter().map(|span| span.text).collect()
    }

    #[test]
    fn stops_dividing_columns_that_a_band_of_crossing_lines_swallows() {
        let mut spans = Vec::new();
        for line in 0..40 {
            let y = 1.2 * line as f32;
            spans.push(span("left", 0.0, y, 150.0, 10.0));
            spans.push(span("right", 250.0, y, 150.0, 10.0));
        }
        for line in 0..7 {
            spans.push(span("across", 0.0, 8.0 * line as f32, 400.0, 10.0));
        }
        assert_eq!(reading_order(spans).len(), 87);
    }

    #[test]
    fn reads_each_column_through_below_a_title_that_spans_both() {
        let mut spans = vec![span("Title", 50.0, 664.0, 400.0, 10.0)];
        for line in 0..8 {
            let y = 650.0 - 12.0 * line as f32;
            spans.push(span(&format!("left {line}"), 50.0, y, 200.0, 10.0));
            spans.push(span(&format!("right {line}"), 270.0, y, 200.0, 10.0));
        }
        let expected: Vec<String> = std::iter::once("Title".to_owned())
            .chain((0..8).map(|line| format!("left {line}")))
            .chain((0..8).map(|line| format!("right {line}")))
            .collect();
        assert_eq!(texts(reading_order(spans)), expected);
    }

    #[test]
    fn reads_a_table_of_one_line_rows_across() {
        let mut spans = Vec::new();
        for (row, (name, value)) in [("Fruit", "Colour"), ("Apple", "Red"), ("Lime", "Green")]
            .into_iter()
            .enumerate()
        {
            let y = 700.0 - 14.0 * row as f32;
            spans.push(span(value, 200.0, y, 40.0, 10.0));
            spans.push(span(name, 50.0, y, 30.0, 10.0));
        }
        assert_eq!(
            texts(reading_order(spans)),
            ["Fruit", "Colour", "Apple", "Red", "Lime", "Green"]
        );
    }

    #[test]
    fn reads_each_cell_of_a_table_row_in_turn() {
        let mut spans = Vec::new();
        for (row, label) in ["Knowledge", "Skills"].into_iter().enumerate() {
            let y = 700.0 - 36.0 * row as f32;
            spans.push(span(label, 50.0, y, 60.0, 10.0));
            for line in 0..3 {
                let text = format!("{label} line {line}");
                spans.push(span(&text, 200.0, y - 12.0 * line as f32, 250.0, 10.0));
            }
        }
        assert_eq!(
            texts(reading_order(spans)),
            [
                "Knowledge",
                "Knowledge line 0",
                "Knowledge line 1",
                "Knowledge line 2",
                "Skills",
                "Skills line 0",
                "Skills line 1",
                "Skills line 2",
            ]
        );
    }

    fn page_with_notes(sides_with_notes: &[&str]) -> Vec<Span> {
        let mut spans = Vec::new();
        for (side, x) in [("left", 50.0), ("right", 270.0)] {
            for line in 0..6 {
                let y = 650.0 - 12.0 * line as f32;
                spans.push(span(&format!("{side} {line}"), x, y, 200.0, 10.0));
            }
            if sides_with_notes.contains(&side) {
                for note in 0..2 {
                    let y = 560.0 - 10.0 * note as f32;
                    spans.push(span(&format!("{side} note {note}"), x, y, 200.0, 8.0));
                }
            }
        }
        spans
    }

    #[test]
    fn reads_notes_after_both_columns() {
        let expected: Vec<String> = (0..6)
            .map(|line| format!("left {line}"))
            .chain((0..6).map(|line| format!("right {line}")))
            .chain((0..2).map(|note| format!("left note {note}")))
            .chain((0..2).map(|note| format!("right note {note}")))
            .collect();
        assert_eq!(
            texts(reading_order(page_with_notes(&["left", "right"]))),
            expected
        );
        let expected: Vec<String> = (0..6)
            .map(|line| format!("left {line}"))
            .chain((0..6).map(|line| format!("right {line}")))
            .chain((0..2).map(|note| format!("left note {note}")))
            .collect();
        assert_eq!(texts(reading_order(page_with_notes(&["left"]))), expected);
    }
}
