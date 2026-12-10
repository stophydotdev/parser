/// Whether a link's `href` leads somewhere the Markdown can point: not empty, not a jump
/// within the page, and not a scheme that runs code.
pub(in crate::formats) fn is_followable(href: &str) -> bool {
    let compact: String = href
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        .take(11)
        .collect::<String>()
        .to_ascii_lowercase();
    !href.is_empty()
        && !href.starts_with('#')
        && !["javascript:", "vbscript:", "data:"]
            .iter()
            .any(|scheme| compact.starts_with(scheme))
}

/// Whether an image's source can be written as an address: not empty and not inline data.
pub(super) fn is_addressable(source: &str) -> bool {
    !source.is_empty() && !super::srcset::is_data(source.as_bytes())
}
