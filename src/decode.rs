use std::borrow::Cow;
use std::io::Read;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252, X_USER_DEFINED};

use crate::ExtractError;

const MAX_DECODED_BYTES: u64 = 256 << 20;
const META_SCAN_BYTES: usize = 16 << 10;

/// A response body with its transfer and content codings removed.
pub(crate) struct Body<'a> {
    pub bytes: Cow<'a, [u8]>,
    pub content_type: Option<&'a str>,
    /// The HTTP status code, when the bytes were a response.
    pub status: Option<u16>,
}

/// Strips an HTTP response head, chunked framing and content codings from raw bytes.
///
/// Bytes that are not an HTTP response pass through, except that a gzip or zstd stream is
/// recognized by its magic number and expanded.
pub(crate) fn body(input: &[u8]) -> Result<Body<'_>, ExtractError> {
    let Some((status, headers, payload)) = response(input) else {
        let bytes = match sniffed_coding(input) {
            Some(coding) => Cow::Owned(expand(coding, input)?),
            None => Cow::Borrowed(input),
        };
        return Ok(Body {
            bytes,
            content_type: None,
            status: None,
        });
    };
    let mut bytes = Cow::Borrowed(payload);
    if codings(headers, "transfer-encoding").any(|coding| coding.eq_ignore_ascii_case("chunked")) {
        bytes = Cow::Owned(dechunk(payload));
    }
    let content_codings: Vec<&str> = codings(headers, "content-encoding").collect();
    for coding in content_codings.into_iter().rev() {
        let Some(coding) = Coding::named(coding) else {
            continue;
        };
        match expand(coding, &bytes) {
            Ok(expanded) => bytes = Cow::Owned(expanded),
            Err(_) if looks_like_text(&bytes) => break,
            Err(error) => return Err(error),
        }
    }
    if let Some(coding) = sniffed_coding(&bytes) {
        bytes = Cow::Owned(expand(coding, &bytes)?);
    }
    Ok(Body {
        bytes,
        content_type: header(headers, "content-type").next(),
        status,
    })
}

fn response(input: &[u8]) -> Option<(Option<u16>, &str, &[u8])> {
    let mut rest = input;
    loop {
        if !rest.starts_with(b"HTTP/") {
            return None;
        }
        let (end, gap) = memchr::memmem::find(rest, b"\r\n\r\n")
            .map(|end| (end, 4))
            .or_else(|| memchr::memmem::find(rest, b"\n\n").map(|end| (end, 2)))
            .unwrap_or((rest.len(), 0));
        let head = std::str::from_utf8(&rest[..end]).ok()?;
        let body = &rest[end + gap..];
        let status = head.split_whitespace().nth(1).unwrap_or_default();
        if status.len() == 3 && status.starts_with('1') && status != "101" {
            rest = body;
            continue;
        }
        let headers = head.split_once('\n').map_or("", |(_, headers)| headers);
        return Some((status.parse().ok(), headers, body));
    }
}

fn header<'a>(headers: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    headers.lines().filter_map(move |line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn codings<'a>(headers: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    header(headers, name)
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|coding| !coding.is_empty())
}

fn dechunk(mut input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    while let Some(line_end) = memchr::memchr(b'\n', input) {
        let line = std::str::from_utf8(&input[..line_end]).unwrap_or_default();
        let digits = line.split(';').next().unwrap_or_default().trim();
        let Ok(size) = usize::from_str_radix(digits, 16) else {
            break;
        };
        input = &input[line_end + 1..];
        if size == 0 {
            return output;
        }
        let take = size.min(input.len());
        output.extend_from_slice(&input[..take]);
        input = &input[take..];
        input = input.strip_prefix(b"\r").unwrap_or(input);
        input = input.strip_prefix(b"\n").unwrap_or(input);
    }
    output.extend_from_slice(input);
    output
}

#[derive(Clone, Copy)]
enum Coding {
    Gzip,
    Deflate,
    Brotli,
    Zstd,
}

impl Coding {
    fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        match name.as_str() {
            "gzip" | "x-gzip" => Some(Self::Gzip),
            "deflate" => Some(Self::Deflate),
            "br" => Some(Self::Brotli),
            "zstd" => Some(Self::Zstd),
            _ => None,
        }
    }
}

fn sniffed_coding(bytes: &[u8]) -> Option<Coding> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        Some(Coding::Gzip)
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Some(Coding::Zstd)
    } else {
        None
    }
}

fn looks_like_text(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|&byte| byte == b'<')
}

fn expand(coding: Coding, input: &[u8]) -> Result<Vec<u8>, ExtractError> {
    let mut output = Vec::with_capacity(input.len().saturating_mul(4));
    let read = match coding {
        Coding::Gzip => read_all(flate2::read::MultiGzDecoder::new(input), &mut output),
        Coding::Deflate => {
            let zlib = read_all(flate2::read::ZlibDecoder::new(input), &mut output);
            if zlib.is_err() {
                output.clear();
                read_all(flate2::read::DeflateDecoder::new(input), &mut output)
            } else {
                zlib
            }
        }
        Coding::Brotli => read_all(
            brotli_decompressor::Decompressor::new(input, 4096),
            &mut output,
        ),
        Coding::Zstd => ruzstd::decoding::StreamingDecoder::new(input)
            .map_err(std::io::Error::other)
            .and_then(|decoder| read_all(decoder, &mut output)),
    };
    match read {
        Ok(()) => Ok(output),
        Err(_) => Err(ExtractError::Undecodable),
    }
}

fn read_all(reader: impl Read, output: &mut Vec<u8>) -> std::io::Result<()> {
    let mut limited = reader.take(MAX_DECODED_BYTES + 1);
    limited.read_to_end(output)?;
    if output.len() as u64 > MAX_DECODED_BYTES {
        return Err(std::io::Error::other("decoded body is too large"));
    }
    Ok(())
}

/// Decodes HTML bytes to text using the byte order mark, the `Content-Type` charset, a
/// `<meta>` declaration, or detection, in that order.
pub(crate) fn html_text<'a>(bytes: &'a [u8], content_type: Option<&str>) -> Cow<'a, str> {
    if let Some((encoding, bom)) = Encoding::for_bom(bytes) {
        return encoding.decode_without_bom_handling(&bytes[bom..]).0;
    }
    let declared = content_type
        .and_then(charset_parameter)
        .or_else(|| meta_charset(&bytes[..bytes.len().min(META_SCAN_BYTES)]));
    let encoding = match declared {
        Some(encoding) => encoding,
        None if std::str::from_utf8(bytes).is_ok() => UTF_8,
        None => {
            let mut detector =
                chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
            detector.feed(bytes, true);
            detector.guess(None, chardetng::Utf8Detection::Allow)
        }
    };
    encoding.decode_without_bom_handling(bytes).0
}

fn charset_parameter(content_type: &str) -> Option<&'static Encoding> {
    content_type.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| label(value.trim().trim_matches(['"', '\''])))
            .flatten()
    })
}

fn label(name: &str) -> Option<&'static Encoding> {
    let encoding = Encoding::for_label_no_replacement(name.as_bytes())?;
    Some(if encoding == UTF_16LE || encoding == UTF_16BE {
        UTF_8
    } else if encoding == X_USER_DEFINED {
        WINDOWS_1252
    } else {
        encoding
    })
}

fn meta_charset(head: &[u8]) -> Option<&'static Encoding> {
    let mut at = 0;
    while let Some(offset) = memchr::memchr(b'<', &head[at..]) {
        at += offset + 1;
        let rest = &head[at..];
        if rest.len() > 4 && rest[..4].eq_ignore_ascii_case(b"meta") {
            let end = memchr::memchr(b'>', rest).unwrap_or(rest.len());
            let tag = String::from_utf8_lossy(&rest[4..end]).to_ascii_lowercase();
            if let Some(found) = meta_tag_charset(&tag) {
                return Some(found);
            }
        } else if rest.len() > 4 && rest[..4].eq_ignore_ascii_case(b"body") {
            return None;
        }
    }
    None
}

fn meta_tag_charset(tag: &str) -> Option<&'static Encoding> {
    let mut charset = None;
    let mut equiv = false;
    let mut content = None;
    for (name, value) in attributes(tag) {
        match name {
            "charset" => charset = Some(value),
            "http-equiv" => equiv = value.trim() == "content-type",
            "content" => content = Some(value),
            _ => {}
        }
    }
    if let Some(name) = charset {
        return label(name.trim());
    }
    content
        .filter(|_| equiv)
        .and_then(|content| charset_parameter(&format!("x;{content}")))
}

/// Splits the attributes of a lowercased start tag into names and values.
fn attributes(tag: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = tag;
    std::iter::from_fn(move || {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len())
            .max(1);
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            return Some((name, ""));
        };
        let after = after.trim_start();
        let (value, remaining) = if let Some(quote @ ('"' | '\'')) = after.chars().next() {
            let inner = &after[1..];
            let end = inner.find(quote).unwrap_or(inner.len());
            (&inner[..end], inner.get(end + 1..).unwrap_or_default())
        } else {
            let end = after
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(after.len());
            (&after[..end], &after[end..])
        };
        rest = remaining;
        Some((name, value))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn strips_http_framing_and_content_codings() {
        let page = b"<html><body>caf\xc3\xa9</body></html>";
        let mut response =
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        let compressed = gzip(page);
        let (first, second) = compressed.split_at(10);
        for chunk in [first, second] {
            response.extend_from_slice(format!("{:x};ext=1\r\n", chunk.len()).as_bytes());
            response.extend_from_slice(chunk);
            response.extend_from_slice(b"\r\n");
        }
        response.extend_from_slice(b"0\r\n\r\n");
        let body = body(&response).unwrap();
        assert_eq!(body.bytes.as_ref(), page);
        assert_eq!(body.content_type, Some("text/html; charset=utf-8"));
        assert_eq!(body.status, Some(200));
    }

    #[test]
    fn expands_sniffed_gzip_without_headers() {
        let page = b"<!doctype html><p>hi";
        assert_eq!(body(&gzip(page)).unwrap().bytes.as_ref(), page);
        assert!(matches!(body(page).unwrap().bytes, Cow::Borrowed(_)));
    }

    #[test]
    fn keeps_a_body_whose_declared_coding_is_wrong() {
        let response = b"HTTP/1.1 200 OK\r\ncontent-encoding: br\r\n\r\n<html>plain</html>";
        assert_eq!(
            body(response).unwrap().bytes.as_ref(),
            b"<html>plain</html>"
        );
        let broken = b"HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\n\r\n\x1f\x8b\x08garbage";
        assert_eq!(body(broken).err(), Some(ExtractError::Undecodable));
    }

    #[test]
    fn picks_the_charset_from_header_then_meta_then_detection() {
        let latin = b"<meta charset=\"windows-1252\"><p>caf\xe9";
        assert_eq!(
            html_text(latin, None),
            "<meta charset=\"windows-1252\"><p>caf\u{e9}"
        );
        assert_eq!(
            html_text(b"<p>caf\xe9", Some("text/html; charset=ISO-8859-1")),
            "<p>caf\u{e9}"
        );
        let equiv = b"<meta http-equiv=Content-Type content=\"text/html; charset=koi8-r\">\xc1";
        assert!(html_text(equiv, None).ends_with('\u{430}'));
        assert_eq!(html_text(b"\xef\xbb\xbf<p>x", None), "<p>x");
        let undeclared = "<p>Fran\u{e7}ais d\u{e9}j\u{e0} \u{e9}t\u{e9} tr\u{e8}s".as_bytes();
        let (latin1, _, _) = WINDOWS_1252.encode(std::str::from_utf8(undeclared).unwrap());
        assert_eq!(
            html_text(&latin1, None),
            std::str::from_utf8(undeclared).unwrap()
        );
    }
}
