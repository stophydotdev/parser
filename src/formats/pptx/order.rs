use super::slide::Rect;

/// The indices of `rects` in reading order. The slide is cut into rows along
/// horizontal gaps, rows into columns along vertical gaps, and so on; shapes
/// that cannot be separated read top to bottom, then left to right.
pub(in crate::formats) fn reading_order(rects: &[Rect]) -> Vec<usize> {
    let mut order = Vec::with_capacity(rects.len());
    cut(rects, (0..rects.len()).collect(), &mut order);
    order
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
    use super::reading_order;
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
}
