use super::paths::Rule;
use super::{Item, Region, SNAP, segments, visual_rows};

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
