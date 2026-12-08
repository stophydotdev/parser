/// The longest header block read, so bytes without one are not scanned line by line.
const MAX_HEAD: usize = 64 << 10;

/// The header fields of a MIME entity or WARC record, in order, with folded lines joined.
pub(super) struct Fields(Vec<(String, String)>);

impl Fields {
    /// Splits bytes at the first blank line into header fields and the body after it, or
    /// returns `None` when no blank line ends a header block.
    pub(super) fn split(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let mut at = 0;
        while let Some(end) = memchr::memchr(b'\n', &bytes[at..bytes.len().min(MAX_HEAD)]) {
            let line = &bytes[at..at + end];
            if line.is_empty() || line == b"\r" {
                let head = String::from_utf8_lossy(&bytes[..at]);
                return Some((Self::parse(&head), &bytes[at + end + 1..]));
            }
            at += end + 1;
        }
        None
    }

    fn parse(head: &str) -> Self {
        let mut fields: Vec<(String, String)> = Vec::new();
        for line in head.lines() {
            if line.starts_with([' ', '\t']) {
                if let Some((_, value)) = fields.last_mut() {
                    value.push(' ');
                    value.push_str(line.trim());
                }
            } else if let Some((name, value)) = line.split_once(':') {
                fields.push((name.trim().to_owned(), value.trim().to_owned()));
            }
        }
        Self(fields)
    }

    /// The first value of the field `name`, matched without regard to case.
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// The media type of a `Content-Type` value, such as `text/html`, without its parameters.
pub(super) fn media_type(content_type: &str) -> &str {
    content_type.split(';').next().unwrap_or_default().trim()
}

/// The value of the parameter `name` in a header value such as `text/html; charset="utf-8"`.
pub(super) fn parameter<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    value.split(';').skip(1).find_map(|parameter| {
        let (key, value) = parameter.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().trim_matches('"'))
    })
}

/// Decodes quoted-printable bytes: `=XX` escapes become the bytes they name and soft line
/// breaks are removed. A malformed escape is kept as written.
pub(super) fn quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(at) = memchr::memchr(b'=', rest) {
        output.extend_from_slice(&rest[..at]);
        let after = &rest[at + 1..];
        let padding = after
            .iter()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
            .count();
        let line_break = &after[padding..];
        rest = if let Some(next) = line_break
            .strip_prefix(b"\r\n")
            .or_else(|| line_break.strip_prefix(b"\n"))
        {
            next
        } else if let [high, low, next @ ..] = after
            && let (Some(high), Some(low)) = (hex(*high), hex(*low))
        {
            output.push(high << 4 | low);
            next
        } else {
            output.push(b'=');
            after
        };
    }
    output.extend_from_slice(rest);
    output
}

fn hex(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

/// Decodes base64, skipping line breaks and any other byte outside the alphabet, up to the
/// first `=`.
pub(super) fn base64(bytes: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(bytes.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0u32);
    for &byte in bytes {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        bits = (bits << 6 | u32::from(value)) & 0xffff;
        count += 6;
        if count >= 8 {
            count -= 8;
            output.push((bits >> count) as u8);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_folded_fields_and_parameters() {
        let (fields, body) = Fields::split(
            b"MIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\ttype=\"text/html\";\r\n\tboundary=\"----=_Part_1\"\r\n\r\nbody",
        )
        .unwrap();
        assert_eq!(body, b"body");
        let content_type = fields.get("content-type").unwrap();
        assert_eq!(media_type(content_type), "multipart/related");
        assert_eq!(parameter(content_type, "boundary"), Some("----=_Part_1"));
        assert_eq!(parameter(content_type, "TYPE"), Some("text/html"));
        assert_eq!(fields.get("mime-version"), Some("1.0"));
        assert!(Fields::split(b"No blank line\r\n").is_none());
    }

    #[test]
    fn decodes_quoted_printable() {
        assert_eq!(
            quoted_printable(b"caf=C3=A9 a=3Db, soft=\r\nbreak =  \nand =ZZ="),
            "caf\u{e9} a=b, softbreak and =ZZ=".as_bytes()
        );
    }

    #[test]
    fn decodes_base64_across_lines() {
        assert_eq!(base64(b"SGVsbG8s\r\nIHdvcmxk\r\nIQ=="), b"Hello, world!");
        assert_eq!(base64(b"YQ"), b"a");
    }
}
