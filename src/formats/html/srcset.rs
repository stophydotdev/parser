use super::parse::is_space;

/// The byte range of the widest candidate in a `srcset`, judged by its `w` or `x`
/// descriptor, or the first when none has one.
pub(super) fn largest(set: &[u8]) -> Option<(usize, usize)> {
    let mut best: Option<((usize, usize), f64)> = None;
    let mut at = 0;
    while at < set.len() {
        while at < set.len() && (is_space(set[at]) || set[at] == b',') {
            at += 1;
        }
        let start = at;
        while at < set.len() && !is_space(set[at]) {
            at += 1;
        }
        let mut end = at;
        let ended = end > start && set[end - 1] == b',';
        if ended {
            end -= 1;
        }
        let descriptor_start = at;
        if !ended {
            while at < set.len() && set[at] != b',' {
                at += 1;
            }
        }
        if end == start || set[start..end].starts_with(b"data:") {
            continue;
        }
        let size = std::str::from_utf8(&set[descriptor_start..at])
            .ok()
            .and_then(|descriptor| {
                let descriptor = descriptor.trim();
                let number = descriptor.strip_suffix(['w', 'x', 'W', 'X'])?;
                number.parse::<f64>().ok()
            })
            .unwrap_or(1.0);
        if best.is_none_or(|(_, top)| size > top) {
            best = Some(((start, end), size));
        }
    }
    best.map(|(range, _)| range)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widest(set: &str) -> Option<&str> {
        largest(set.as_bytes()).map(|(start, end)| &set[start..end])
    }

    #[test]
    fn picks_the_widest_candidate() {
        assert_eq!(widest("a.png 1x, b.png 2x"), Some("b.png"));
        assert_eq!(
            widest(" s.jpg 320w,l.jpg 1200w , m.jpg 800w"),
            Some("l.jpg")
        );
        assert_eq!(widest("only.png"), Some("only.png"));
        assert_eq!(widest("a.png, b.png 3x"), Some("b.png"));
        assert_eq!(
            widest("data:image/png;base64,xyz 2x, real.png"),
            Some("real.png")
        );
        assert_eq!(widest(" , "), None);
    }
}
