/// Resolves a link or image reference against an absolute base URL, as RFC 3986 does.
///
/// Returns the reference unchanged when the base is missing or not absolute.
pub(super) fn resolve(base: Option<&str>, reference: &str) -> String {
    let reference: String = reference
        .trim_matches(|c: char| c.is_ascii_whitespace() || c.is_control())
        .chars()
        .filter(|&c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    if scheme(&reference).is_some() {
        return reference;
    }
    let Some(base) = base.filter(|base| scheme(base).is_some()) else {
        return reference;
    };
    let base = base.split('#').next().unwrap_or(base);
    let Some(scheme_end) = scheme(base) else {
        return reference;
    };
    let (scheme, rest) = base.split_at(scheme_end + 1);
    if let Some(network) = reference.strip_prefix("//") {
        return format!("{scheme}//{network}");
    }
    let (authority, rest) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find(['/', '?']).unwrap_or(after.len());
            (&rest[..end + 2], &after[end..])
        }
        None => ("", rest),
    };
    let (path, query) = rest.split_at(rest.find('?').unwrap_or(rest.len()));
    if reference.is_empty() {
        return format!("{scheme}{authority}{path}{query}");
    }
    if reference.starts_with('#') {
        return format!("{scheme}{authority}{path}{query}{reference}");
    }
    if reference.starts_with('?') {
        return format!("{scheme}{authority}{path}{reference}");
    }
    let split = reference.find(['?', '#']).unwrap_or(reference.len());
    let (reference_path, suffix) = reference.split_at(split);
    let merged = if reference_path.starts_with('/') {
        reference_path.to_owned()
    } else if path.is_empty() && !authority.is_empty() {
        format!("/{reference_path}")
    } else {
        let directory = path.rfind('/').map_or("", |slash| &path[..=slash]);
        format!("{directory}{reference_path}")
    };
    format!("{scheme}{authority}{}{suffix}", without_dots(&merged))
}

/// The host without its port and the path of an absolute URL, in lowercase, or empty strings
/// for parts it lacks.
pub(super) fn host_and_path(url: &str) -> (String, String) {
    let Some(colon) = scheme(url) else {
        return (String::new(), String::new());
    };
    let rest = &url[colon + 1..];
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = match rest.strip_prefix("//") {
        Some(after) => after.split_at(after.find('/').unwrap_or(after.len())),
        None => ("", rest),
    };
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    (host.to_ascii_lowercase(), path.to_ascii_lowercase())
}

/// Returns the index of the colon that ends a URL's scheme.
fn scheme(url: &str) -> Option<usize> {
    let colon = url.find(':')?;
    let name = &url[..colon];
    (name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')))
    .then_some(colon)
}

fn without_dots(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    let parts: Vec<&str> = path.split('/').collect();
    for (index, segment) in parts.iter().enumerate() {
        let last = index + 1 == parts.len();
        match *segment {
            "." => {
                if last {
                    segments.push("");
                }
            }
            ".." => {
                if segments.len() > 1 {
                    segments.pop();
                }
                if last {
                    segments.push("");
                }
            }
            segment => segments.push(segment),
        }
    }
    let joined = segments.join("/");
    if path.starts_with('/') && !joined.starts_with('/') {
        format!("/{joined}")
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::{host_and_path, resolve};

    #[test]
    fn reads_the_lowercase_host_and_path() {
        assert_eq!(
            host_and_path("https://Ana@Forum.Example:8080/Threads/x?page=2#post-4"),
            ("forum.example".to_owned(), "/threads/x".to_owned())
        );
        assert_eq!(host_and_path("/products/a"), (String::new(), String::new()));
    }

    #[test]
    fn resolves_references_like_rfc_3986() {
        let base = Some("http://a/b/c/d;p?q#f");
        for (reference, expected) in [
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//g", "http://g"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y#s", "http://a/b/c/g?y#s"),
            ("#s", "http://a/b/c/d;p?q#s"),
            ("", "http://a/b/c/d;p?q"),
            (".", "http://a/b/c/"),
            ("..", "http://a/b/"),
            ("../..", "http://a/"),
            ("../../../g", "http://a/g"),
            ("g;x=1/../y", "http://a/b/c/y"),
            ("mailto:x@y.z", "mailto:x@y.z"),
            (" https://e.com/x\n", "https://e.com/x"),
        ] {
            assert_eq!(resolve(base, reference), expected, "{reference}");
        }
        assert_eq!(resolve(Some("https://e.com"), "a"), "https://e.com/a");
        assert_eq!(resolve(None, "a/b"), "a/b");
    }
}
