use super::slide::Rect;

/// The indices of `rects` in reading order. The slide is cut into rows along
/// horizontal gaps, rows into columns along vertical gaps, and so on; shapes
/// that cannot be separated read top to bottom, then left to right.
pub(in crate::formats) fn reading_order(rects: &[Rect]) -> Vec<usize> {
    let mut order = Vec::with_capacity(rects.len());
    cut(rects, (0..rects.len()).collect(), &mut order);
    order
}

/// Pairs each label with the body it heads, so that a column reads its
/// heading and then its content: the nearest body that starts below the
/// label within one label height, lies under most of it, is at most twice
/// as wide, and sits under no other label.
pub(super) fn heads(rects: &[Rect], labels: &[bool], bodies: &[bool]) -> Vec<(usize, usize)> {
    let candidates: Vec<(usize, usize)> = rects
        .iter()
        .enumerate()
        .filter(|&(label, head)| labels[label] && head.width > 0.0 && head.height > 0.0)
        .filter_map(|(label, head)| {
            let bottom = head.y + head.height;
            rects
                .iter()
                .enumerate()
                .filter(|&(index, rect)| {
                    let overlap =
                        (head.x + head.width).min(rect.x + rect.width) - head.x.max(rect.x);
                    bodies[index]
                        && rect.y >= bottom - head.height / 2.0
                        && rect.y <= bottom + head.height
                        && overlap >= head.width * 0.6
                        && rect.width <= head.width * 2.0
                })
                .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y))
                .map(|(body, _)| (label, body))
        })
        .collect();
    candidates
        .iter()
        .filter(|(_, body)| candidates.iter().filter(|(_, other)| other == body).count() == 1)
        .copied()
        .collect()
}

/// The smallest rectangle that holds both.
pub(super) fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

fn cut(rects: &[Rect], mut group: Vec<usize>, order: &mut Vec<usize>) {
    if group.len() > 1 {
        for rows in [true, false] {
            let bands = bands(rects, &group, rows);
            if bands.len() > 1 {
                for band in bands {
                    cut(rects, band, order);
                }
                return;
            }
        }
    }
    group.sort_by(|&a, &b| {
        rects[a]
            .y
            .total_cmp(&rects[b].y)
            .then(rects[a].x.total_cmp(&rects[b].x))
    });
    order.extend(group);
}

/// Splits a group into bands along one axis. Shapes overlapping by less than
/// a quarter of the smaller one's extent fall into separate bands.
fn bands(rects: &[Rect], group: &[usize], rows: bool) -> Vec<Vec<usize>> {
    let span = |index: usize| {
        let rect = rects[index];
        if rows {
            (rect.y, rect.height.max(0.0))
        } else {
            (rect.x, rect.width.max(0.0))
        }
    };
    let mut sorted = group.to_vec();
    sorted.sort_by(|&a, &b| span(a).0.total_cmp(&span(b).0));
    let mut bands: Vec<Vec<usize>> = Vec::new();
    let (mut end, mut end_extent) = (f64::NEG_INFINITY, 0.0);
    for index in sorted {
        let (start, extent) = span(index);
        match bands.last_mut() {
            Some(band) if start < end - extent.min(end_extent) * 0.25 => {
                band.push(index);
                if start + extent > end {
                    (end, end_extent) = (start + extent, extent);
                }
            }
            _ => {
                bands.push(vec![index]);
                (end, end_extent) = (start + extent, extent);
            }
        }
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::{heads, reading_order};
    use crate::formats::pptx::slide::Rect;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn reads_rows_before_columns_and_columns_before_misaligned_rows() {
        let grid = [
            rect(50.0, 0.0, 40.0, 10.0),
            rect(0.0, 1.0, 40.0, 10.0),
            rect(0.0, 20.0, 40.0, 10.0),
            rect(50.0, 21.0, 40.0, 10.0),
        ];
        assert_eq!(reading_order(&grid), [1, 0, 2, 3]);

        let columns = [
            rect(50.0, 0.0, 40.0, 60.0),
            rect(0.0, 5.0, 40.0, 10.0),
            rect(0.0, 30.0, 40.0, 10.0),
        ];
        assert_eq!(reading_order(&columns), [1, 2, 0]);
    }

    #[test]
    fn pairs_a_label_only_with_a_body_no_other_label_heads() {
        let rects = [
            rect(0.0, 0.0, 40.0, 5.0),
            rect(0.0, 6.0, 40.0, 30.0),
            rect(50.0, 0.0, 20.0, 5.0),
            rect(70.0, 0.0, 20.0, 5.0),
            rect(50.0, 7.0, 40.0, 30.0),
        ];
        let labels = [true, false, true, true, false];
        let bodies = [false, true, false, false, true];
        assert_eq!(heads(&rects, &labels, &bodies), [(0, 1)]);
    }
}
