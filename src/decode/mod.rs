use std::borrow::Cow;
use std::io::Read;

use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};

use crate::ParseError;

mod charset;
mod text;

pub(crate) use charset::html_text;
pub use text::{DecodeError, Decoded, decode};

const MAX_DECODED_BYTES: usize = 256 << 20;
/// The largest zstd window a body may ask for, the 8 MiB that HTTP's `zstd` coding allows, so
/// the decoder's buffer stays small whatever the frame claims.
const MAX_ZSTD_WINDOW: u64 = 8 << 20;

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
pub(crate) fn body(input: &[u8]) -> Result<Body<'_>, ParseError> {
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

fn expand(coding: Coding, input: &[u8]) -> Result<Vec<u8>, ParseError> {
    expand_within(coding, input, MAX_DECODED_BYTES).map_err(|_| ParseError::Undecodable)
}

/// Why a body did not expand.
enum Expansion {
    TooLarge,
    Corrupt,
}

/// Removes one content coding, refusing once the output would pass `limit` bytes.
fn expand_within(coding: Coding, input: &[u8], limit: usize) -> Result<Vec<u8>, Expansion> {
    let mut output = Vec::with_capacity(input.len().saturating_mul(4).min(limit));
    match coding {
        Coding::Gzip => read_within(flate2::read::MultiGzDecoder::new(input), limit, &mut output)?,
        Coding::Deflate => {
            match read_within(flate2::read::ZlibDecoder::new(input), limit, &mut output) {
                Err(Expansion::Corrupt) => {
                    output.clear();
                    read_within(flate2::read::DeflateDecoder::new(input), limit, &mut output)?;
                }
                result => result?,
            }
        }
        Coding::Brotli => read_within(
            brotli_decompressor::Decompressor::new(input, 4096),
            limit,
            &mut output,
        )?,
        Coding::Zstd => {
            let mut rest = input;
            while !rest.is_empty() {
                match ruzstd::decoding::StreamingDecoder::new_with_max_window_size(
                    &mut rest,
                    MAX_ZSTD_WINDOW,
                ) {
                    Ok(decoder) => read_within(decoder, limit, &mut output)?,
                    Err(FrameDecoderError::ReadFrameHeaderError(
                        ReadFrameHeaderError::SkipFrame { length, .. },
                    )) => rest = rest.get(length as usize..).ok_or(Expansion::Corrupt)?,
                    Err(_) => return Err(Expansion::Corrupt),
                }
            }
        }
    }
    Ok(output)
}

/// Reads to the end in chunks, growing `output` no further than `limit` bytes.
fn read_within(mut reader: impl Read, limit: usize, output: &mut Vec<u8>) -> Result<(), Expansion> {
    let mut chunk = [0u8; 8 << 10];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Expansion::Corrupt),
        };
        let needed = output.len() + read;
        if needed > limit {
            return Err(Expansion::TooLarge);
        }
        if needed > output.capacity() {
            let grown = output.capacity().saturating_mul(2).max(needed).min(limit);
            output.reserve_exact(grown - output.len());
        }
        output.extend_from_slice(&chunk[..read]);
    }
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
        assert_eq!(body(broken).err(), Some(ParseError::Undecodable));
    }
}
