use super::stream::{columns, place};
use super::{Item, largest_font, segments, visual_rows};

/// Text this many times larger than the text beside it is a title next to a paragraph, not a cell.
const TITLE_SCALE: f32 = 2.5;

pub(super) struct AlignedBlock<'a> {
    pub items: Vec<Item<'a>>,
    pub header_split: Option<f32>,
}

pub(super) fn aligned_blocks<'a>(items: &[Item<'a>]) -> Vec<AlignedBlock<'a>> {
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

fn finish<'a>(rows: &[Vec<Item<'a>>], block: &[usize]) -> Option<AlignedBlock<'a>> {
    let (&first, &last) = (block.first()?, block.last()?);
    let tabular: Vec<&Vec<Item>> = block
        .iter()
        .map(|&index| &rows[index])
        .filter(|row| segments(row, 1.0).len() >= 2)
        .collect();
    let header = match block.len() {
        1 => last.checked_sub(1),
        2 | 3 => Some(first),
        _ => None,
    };
    if let Some(short) = header.and_then(|header| short_table(rows, header, last)) {
        return Some(short);
    }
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
    let beside_title = rows.iter().any(|row| {
        let smallest = row
            .iter()
            .map(|item| item.span.font_size)
            .fold(f32::INFINITY, f32::min);
        largest_font(row) > smallest * TITLE_SCALE
    });
    (!crowded && !beside_title).then(|| AlignedBlock {
        items: rows.iter().flatten().copied().collect(),
        header_split: None,
    })
}

/// A bold header over one or two rows of plain values, too short to read as a table by
/// alignment alone.
fn short_table<'a>(rows: &[Vec<Item<'a>>], header: usize, last: usize) -> Option<AlignedBlock<'a>> {
    let (header, values) = (rows.get(header)?, rows.get(header + 1..=last)?);
    let first = values.first()?;
    let font = header[0].span.font_size;
    let (top, bottom) = (header[0].center_y(), first[0].center_y());
    if top - bottom > font * 1.8
        || header.iter().any(|item| !item.span.bold)
        || values.iter().flatten().any(|item| item.span.bold)
    {
        return None;
    }
    let columns = segments(first, 1.0);
    if columns.len() < 3
        || values
            .iter()
            .any(|row| segments(row, 1.0).len() != columns.len())
    {
        return None;
    }
    let headers: Vec<&Item> = columns
        .iter()
        .map(|&(left, _)| {
            header
                .iter()
                .find(|item| (item.span.x - left).abs() <= font * 0.1)
        })
        .collect::<Option<_>>()?;
    let fits = header.iter().all(|item| {
        let next = headers.partition_point(|label| label.span.x <= item.span.x);
        next > 0
            && headers
                .get(next)
                .is_none_or(|label| item.span.x + item.span.width <= label.span.x + font * 0.1)
    });
    fits.then(|| AlignedBlock {
        items: header
            .iter()
            .chain(values.iter().flatten())
            .copied()
            .collect(),
        header_split: Some(f32::midpoint(top, bottom)),
    })
}
