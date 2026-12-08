use pdf_oxide::PdfDocument;
use pdf_oxide::elements::PathOperation;

use super::{Item, SNAP, boxes::BoxedTable};

/// Strokes and shaded boxes drawn on a page, in PDF user space.
#[derive(Debug, Default)]
pub(in crate::formats::pdf) struct Drawing {
    pub(super) horizontal: Vec<Rule>,
    pub(super) vertical: Vec<Rule>,
    pub(super) shades: Vec<Shade>,
    pub(super) boxed_table: Option<BoxedTable>,
}

/// A horizontal or vertical line.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rule {
    /// The y of a horizontal rule or the x of a vertical one.
    pub at: f32,
    pub start: f32,
    pub end: f32,
    /// The edge of a shaded box rather than a stroke.
    pub soft: bool,
}

/// A filled rectangle that is not white.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shade {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
    color: [f32; 3],
}

/// The page's strokes and shaded boxes.
pub(in crate::formats::pdf) fn drawing(
    document: &PdfDocument,
    index: usize,
) -> pdf_oxide::Result<Drawing> {
    let mut drawing = Drawing::default();
    for path in document.extract_paths(index)? {
        let fill = path.stroke_color.is_none().then(|| {
            path.fill_color
                .map_or([0.0; 3], |color| [color.r, color.g, color.b])
        });
        for points in subpaths(&path.operations) {
            match fill.and_then(|color| rectangle(&points, color)) {
                Some(shade) => drawing.shade(shade),
                None => {
                    for pair in points.windows(2) {
                        drawing.segment(pair[0], pair[1]);
                    }
                }
            }
        }
    }
    let shades = std::mem::take(&mut drawing.shades);
    drawing.boxed_table = BoxedTable::detect(&shades);
    drawing.shades = shades
        .iter()
        .enumerate()
        .filter(|&(index, inner)| {
            !shades.iter().enumerate().any(|(other, outer)| {
                other != index
                    && outer.color == inner.color
                    && outer.left <= inner.left + 0.5
                    && outer.bottom <= inner.bottom + 0.5
                    && outer.right >= inner.right - 0.5
                    && outer.top >= inner.top - 0.5
                    && (other < index || outer.area() > inner.area() + 1.0)
            })
        })
        .map(|(_, shade)| *shade)
        .collect();
    Ok(drawing)
}

impl Drawing {
    #[cfg(test)]
    pub(super) fn from_segments(segments: &[[f32; 4]]) -> Self {
        let mut drawing = Self::default();
        for &[x0, y0, x1, y1] in segments {
            drawing.segment((x0, y0), (x1, y1));
        }
        drawing
    }

    fn segment(&mut self, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
        let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
        if dy < 0.5 && dx >= SNAP {
            self.horizontal.push(Rule::stroke((y0, y1), (x0, x1)));
        } else if dx < 0.5 && dy >= SNAP {
            self.vertical.push(Rule::stroke((x0, x1), (y0, y1)));
        }
    }

    fn shade(&mut self, shade: Shade) {
        let (width, height) = (shade.right - shade.left, shade.top - shade.bottom);
        if height < SNAP && width >= SNAP {
            let y = f32::midpoint(shade.bottom, shade.top);
            self.segment((shade.left, y), (shade.right, y));
        } else if width < SNAP && height >= SNAP {
            let x = f32::midpoint(shade.left, shade.right);
            self.segment((x, shade.bottom), (x, shade.top));
        } else if width >= SNAP && shade.color.iter().any(|&channel| channel < 0.95) {
            self.shades.push(shade);
        }
    }

    /// The merged horizontal and vertical strokes plus the edges of shaded boxes that
    /// hold some but not most of the page's text: chart bars hold none and page
    /// backgrounds hold everything.
    pub(super) fn ruling(&self, items: &[Item]) -> (Vec<Rule>, Vec<Rule>) {
        let (mut horizontal, mut vertical) = (self.horizontal.clone(), self.vertical.clone());
        for shade in &self.shades {
            let inside = items
                .iter()
                .filter(|item| shade.contains(item.center_x(), item.center_y()))
                .count();
            if inside > 0 && inside * 2 <= items.len() {
                let edge = |at, start, end| Rule {
                    at,
                    start,
                    end,
                    soft: true,
                };
                horizontal.push(edge(shade.bottom, shade.left, shade.right));
                horizontal.push(edge(shade.top, shade.left, shade.right));
                vertical.push(edge(shade.left, shade.bottom, shade.top));
                vertical.push(edge(shade.right, shade.bottom, shade.top));
            }
        }
        (merge(horizontal), merge(vertical))
    }
}

impl Rule {
    /// A stroke between two ends, given as their coordinates across and along the rule.
    fn stroke(across: (f32, f32), along: (f32, f32)) -> Self {
        Self {
            at: f32::midpoint(across.0, across.1),
            start: along.0.min(along.1),
            end: along.0.max(along.1),
            soft: false,
        }
    }
}

impl Shade {
    fn area(&self) -> f32 {
        (self.right - self.left) * (self.top - self.bottom)
    }

    pub(super) fn contains(&self, x: f32, y: f32) -> bool {
        (self.left..=self.right).contains(&x) && (self.bottom..=self.top).contains(&y)
    }
}

/// Each subpath as a polyline; curves end a polyline.
fn subpaths(operations: &[PathOperation]) -> Vec<Vec<(f32, f32)>> {
    let mut subpaths: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    for operation in operations {
        match *operation {
            PathOperation::MoveTo(x, y) | PathOperation::CurveTo(_, _, _, _, x, y) => {
                subpaths.push(std::mem::take(&mut current));
                current.push((x, y));
            }
            PathOperation::LineTo(x, y) => current.push((x, y)),
            PathOperation::Rectangle(x, y, width, height) => {
                subpaths.push(std::mem::take(&mut current));
                subpaths.push(vec![
                    (x, y),
                    (x + width, y),
                    (x + width, y + height),
                    (x, y + height),
                    (x, y),
                ]);
            }
            PathOperation::ClosePath => {
                if let Some(&start) = current.first() {
                    current.push(start);
                }
            }
        }
    }
    subpaths.push(current);
    subpaths.retain(|points| points.len() > 1);
    subpaths
}

/// The box a closed axis-aligned four-sided polyline encloses.
fn rectangle(points: &[(f32, f32)], color: [f32; 3]) -> Option<Shade> {
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5;
    let corners = match points {
        [first, .., last] if points.len() == 5 && near(*first, *last) => &points[..4],
        _ if points.len() == 4 => points,
        _ => return None,
    };
    let aligned = (0..4).all(|index| {
        let (a, b) = (corners[index], corners[(index + 1) % 4]);
        (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5
    });
    let (left, bottom, right, top) = corners.iter().fold(
        (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ),
        |(left, bottom, right, top), &(x, y)| {
            (left.min(x), bottom.min(y), right.max(x), top.max(y))
        },
    );
    aligned.then_some(Shade {
        left,
        bottom,
        right,
        top,
        color,
    })
}

/// Joins collinear rules that touch or overlap.
pub(super) fn merge(mut rules: Vec<Rule>) -> Vec<Rule> {
    rules.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut merged = Vec::new();
    let mut start = 0;
    for index in 1..=rules.len() {
        if index == rules.len() || rules[index].at - rules[index - 1].at > 1.0 {
            let group = &mut rules[start..index];
            let at = group.iter().map(|rule| rule.at).sum::<f32>() / group.len() as f32;
            group.sort_by(|a, b| a.start.total_cmp(&b.start));
            let mut current: Option<Rule> = None;
            for rule in group.iter() {
                match &mut current {
                    Some(open) if rule.start <= open.end + SNAP => {
                        open.end = open.end.max(rule.end);
                        open.soft &= rule.soft;
                    }
                    _ => {
                        merged.extend(current);
                        current = Some(Rule { at, ..*rule });
                    }
                }
            }
            merged.extend(current);
            start = index;
        }
    }
    merged
}
