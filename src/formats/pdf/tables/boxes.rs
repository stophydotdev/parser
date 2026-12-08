use super::paths::Shade;
use super::{Item, Region, SNAP, text};
use crate::model::Cell;

/// A table drawn as repeated text boxes with matching column edges and row tops.
#[derive(Debug)]
pub(super) struct BoxedTable {
    left: f32,
    right: f32,
    bottom: f32,
    tops: Vec<f32>,
    gutters: Vec<f32>,
}

impl BoxedTable {
    pub(super) fn detect(shades: &[Shade]) -> Option<Self> {
        if shades.len() < 9 {
            return None;
        }
        let mut boxes = shades.to_vec();
        boxes.sort_unstable_by(|a, b| a.left.total_cmp(&b.left).then(a.right.total_cmp(&b.right)));
        let columns: Vec<&[Shade]> = boxes
            .chunk_by(|a, b| (a.left - b.left).abs() < 1.0 && (a.right - b.right).abs() < 1.0)
            .filter(|column| column.len() >= 3)
            .collect();
        if columns.len() < 3
            || columns
                .windows(2)
                .any(|pair| pair[0][0].right >= pair[1][0].left)
        {
            return None;
        }
        let mut edges: Vec<(f32, usize)> = columns
            .iter()
            .enumerate()
            .flat_map(|(column, boxes)| boxes.iter().map(move |shade| (shade.top, column)))
            .collect();
        edges.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let tops: Vec<f32> = edges
            .chunk_by(|a, b| a.0 - b.0 <= SNAP)
            .filter_map(|row| {
                let max = row.first()?.0;
                let min = row.last()?.0;
                let first = row.first()?.1;
                let second = row.iter().find(|&&(_, column)| column != first)?.1;
                let third = row
                    .iter()
                    .any(|&(_, column)| column != first && column != second);
                (max - min <= SNAP && third).then_some(max)
            })
            .collect();
        if tops.len() < 3
            || tops.len().saturating_mul(columns.len()) > edges.len().saturating_mul(2)
        {
            return None;
        }
        let &last = tops.last()?;
        let bottom = columns
            .iter()
            .flat_map(|&column| column)
            .filter(|shade| (shade.top - last).abs() <= SNAP)
            .map(|shade| shade.bottom)
            .min_by(f32::total_cmp)?;
        let gutters = columns
            .windows(2)
            .map(|pair| f32::midpoint(pair[0][0].right, pair[1][0].left))
            .collect();
        Some(Self {
            left: columns.first()?[0].left,
            right: columns.last()?[0].right,
            bottom,
            tops,
            gutters,
        })
    }

    pub(super) fn area(&self) -> Region {
        Region {
            left: self.left,
            right: self.right,
            bottom: self.bottom,
            top: self.tops[0],
            splits: Vec::new(),
        }
    }

    /// The box tops start new rows, with lines wrapped inside each resulting cell.
    pub(super) fn rows(&self, items: &[Item]) -> Option<Vec<Vec<Cell>>> {
        let columns = self.gutters.len() + 1;
        let mut rows = vec![vec![Vec::<Item>::new(); columns]; self.tops.len()];
        for &item in items {
            let column = self.gutters.partition_point(|&x| x < item.center_x());
            let row = self
                .tops
                .partition_point(|&y| y >= item.center_y())
                .saturating_sub(1);
            rows[row][column].push(item);
        }
        if rows
            .iter()
            .filter(|row| row.iter().filter(|cell| !cell.is_empty()).count() >= 3)
            .count()
            < 3
        {
            return None;
        }
        Some(
            rows.into_iter()
                .map(|row| {
                    row.into_iter()
                        .map(|items| Cell {
                            text: text(&items),
                            colspan: 1,
                            rowspan: 1,
                        })
                        .collect()
                })
                .collect(),
        )
    }
}
