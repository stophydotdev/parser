use super::parse::is_space;

/// Whether a source is inline `data:`, in any case and after leading whitespace.
pub(super) fn is_data(source: &[u8]) -> bool {
    source
        .trim_ascii_start()
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"data:"))
}

/// The byte range of the widest candidate in a `srcset`, judged by its `w` or `x`
/// descriptor, or the first when none has one. Inline `data:` candidates count only with
/// `data`, and then only they do.
pub(super) fn largest(set: &[u8], data: bool) -> Option<(usize, usize)> {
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
        if end == start || is_data(&set[start..end]) != data {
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
        largest(set.as_bytes(), false).map(|(start, end)| &set[start..end])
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
        let inline = "data:image/png;base64,AA 2x";
        assert_eq!(largest(inline.as_bytes(), true), Some((0, 24)));
        assert!(is_data(b" DATA:image/png,x"));
    }
}
