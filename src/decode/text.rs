use std::borrow::Cow;

use encoding_rs::{CoderResult, Encoding, UTF_8};

use super::charset::{Markup, encoding};
use super::{Coding, Expansion, expand_within, sniffed_coding};

/// Bytes decoded to text per step, so text grows in bounded steps.
const CHUNK_BYTES: usize = 8 << 10;

/// A response body as text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decoded {
    pub text: String,
    /// The `Content-Type` without its parameters, in lowercase, such as `application/xml`.
    /// `None` without a header, or when the header named a gzip file that was expanded.
    pub media_type: Option<String>,
    /// The name of the character set the text was read in, such as `UTF-8` or `windows-1252`.
    pub encoding: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum DecodeError {
    #[error("decoded body would exceed {max_bytes} bytes")]
    TooLarge { max_bytes: usize },
    #[error("content coding `{coding}` is not supported")]
    UnsupportedCoding { coding: String },
    #[error("response body could not be decompressed")]
    Undecodable,
}

/// Decodes a response body that is not a document to convert, such as JSON from an API or a
/// sitemap, to text.
///
/// Removes the `Content-Encoding` codings (`gzip`, `deflate`, `br` and `zstd`) in the order
/// the header lists them, then expands a gzip file, as a `.xml.gz` sitemap is. Reads the
/// character set from a byte order mark, the `Content-Type` charset, an XML declaration for
/// XML, a `<meta>` tag for HTML, valid UTF-8, or detection, in that order. Fails with
/// [`DecodeError::TooLarge`] before the decoded body or its text passes `max_bytes`.
pub fn decode(
    body: &[u8],
    content_type: Option<&str>,
    content_encoding: Option<&str>,
    max_bytes: usize,
) -> Result<Decoded, DecodeError> {
    let codings = content_encoding
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("identity"))
        .map(|name| {
            Coding::named(name).ok_or_else(|| DecodeError::UnsupportedCoding {
                coding: name.to_owned(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let failed = |expansion| match expansion {
        Expansion::TooLarge => DecodeError::TooLarge { max_bytes },
        Expansion::Corrupt => DecodeError::Undecodable,
    };
    let mut bytes = Cow::Borrowed(body);
    let layers = codings.len();
    for (layer, coding) in codings.into_iter().rev().enumerate() {
        let limit = if layer + 1 == layers {
            max_bytes
        } else {
            max_bytes.max(body.len())
        };
        bytes = Cow::Owned(expand_within(coding, &bytes, limit).map_err(failed)?);
    }
    let mut media_type = content_type
        .and_then(|value| value.split(';').next())
        .map(|essence| essence.trim().to_ascii_lowercase())
        .filter(|essence| !essence.is_empty());
    if let Some(Coding::Gzip) = sniffed_coding(&bytes) {
        bytes = Cow::Owned(expand_within(Coding::Gzip, &bytes, max_bytes).map_err(failed)?);
        media_type = media_type.filter(|essence| !essence.contains("gzip"));
    }
    if bytes.len() > max_bytes {
        return Err(DecodeError::TooLarge { max_bytes });
    }
    let markup = match media_type.as_deref() {
        Some("text/html" | "application/xhtml+xml") => Markup::Html,
        Some(essence) if essence.ends_with("xml") => Markup::Xml,
        Some(_) => Markup::Other,
        None if bytes.trim_ascii_start().starts_with(b"<?xml") => Markup::Xml,
        None => Markup::Html,
    };
    let charset = media_type.is_some().then_some(content_type).flatten();
    let (found, bom) = encoding(&bytes, charset, markup);
    Ok(Decoded {
        text: transcode(found, &bytes[bom..], max_bytes)?,
        media_type,
        encoding: found.name(),
    })
}

/// Decodes to UTF-8 a step at a time, refusing once the text passes `max_bytes`.
fn transcode(
    encoding: &'static Encoding,
    bytes: &[u8],
    max_bytes: usize,
) -> Result<String, DecodeError> {
    if encoding == UTF_8
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return Ok(text.to_owned());
    }
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut text = String::new();
    let mut rest = bytes;
    loop {
        let step = &rest[..rest.len().min(CHUNK_BYTES)];
        let last = step.len() == rest.len();
        text.reserve_exact(
            decoder
                .max_utf8_buffer_length(step.len())
                .unwrap_or(step.len().saturating_mul(3)),
        );
        let (result, read, _) = decoder.decode_to_string(step, &mut text, last);
        rest = &rest[read..];
        if text.len() > max_bytes {
            return Err(DecodeError::TooLarge { max_bytes });
        }
        if last && result == CoderResult::InputEmpty {
            return Ok(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(bytes).expect("writes to memory");
        encoder.finish().expect("writes to memory")
    }

    fn zstd(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        ruzstd::encoding::compress(bytes, &mut out, ruzstd::encoding::CompressionLevel::Fastest);
        out
    }

    #[test]
    fn removes_codings_in_header_order() {
        let json = br#"{"results":[1,2,3]}"#;
        let stacked = zstd(&gzip(json));
        let decoded = decode(
            &stacked,
            Some("application/json"),
            Some("gzip, zstd"),
            1 << 20,
        )
        .expect("decodes");
        assert_eq!(decoded.text, r#"{"results":[1,2,3]}"#);
        assert_eq!(decoded.media_type.as_deref(), Some("application/json"));
        assert_eq!(decoded.encoding, "UTF-8");
        let twice = gzip(&gzip(b"abc"));
        assert_eq!(
            decode(&twice, None, Some("gzip, gzip"), 16)
                .expect("decodes")
                .text,
            "abc"
        );
        let frames = [zstd(b"one "), zstd(b"two")].concat();
        assert_eq!(
            decode(&frames, None, Some("zstd"), 64)
                .expect("decodes")
                .text,
            "one two"
        );
        let utf16 =
            decode(b"h\0i\0", Some("text/plain; charset=UTF-16LE"), None, 64).expect("decodes");
        assert_eq!(utf16.text, "hi");
        let hello = decode(b"\x0b\x02\x80hello\x03", None, Some("br"), 64).expect("decodes");
        assert_eq!(hello.text, "hello");
        let mut deflated =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        deflated
            .write_all(b"raw deflate")
            .expect("writes to memory");
        let deflated = deflated.finish().expect("writes to memory");
        assert_eq!(
            decode(&deflated, None, Some("deflate"), 64)
                .expect("decodes")
                .text,
            "raw deflate"
        );
    }

    #[test]
    fn expands_a_gzipped_sitemap_served_as_a_file() {
        let sitemap =
            b"<?xml version='1.0'?><urlset><url><loc>https://a.example/</loc></url></urlset>";
        let decoded =
            decode(&gzip(sitemap), Some("application/x-gzip"), None, 1 << 20).expect("decodes");
        assert!(decoded.text.starts_with("<?xml"));
        assert_eq!(decoded.media_type, None);
    }

    #[test]
    fn reads_the_charset_each_way() {
        let latin = |text: &str| encoding_rs::WINDOWS_1252.encode(text).0.into_owned();
        let xml = [
            b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><t>".as_slice(),
            &latin("caf\u{e9}"),
            b"</t>",
        ]
        .concat();
        assert_eq!(
            decode(&xml, Some("application/xml"), None, 1024)
                .expect("decodes")
                .text,
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><t>caf\u{e9}</t>"
        );
        let header = decode(
            &latin("caf\u{e9}"),
            Some("text/plain; charset=windows-1252"),
            None,
            1024,
        )
        .expect("decodes");
        assert_eq!(
            (header.text.as_str(), header.encoding),
            ("caf\u{e9}", "windows-1252")
        );
        let bom = decode(b"\xef\xbb\xbf{}", Some("application/json"), None, 1024).expect("decodes");
        assert_eq!(bom.text, "{}");
        let koi8 =
            decode(b"<meta charset=koi8-r>\xc1", Some("text/html"), None, 1024).expect("decodes");
        assert!(koi8.text.ends_with('\u{430}'));
    }

    #[test]
    fn refuses_past_the_limit_and_unknown_codings() {
        let bomb = gzip(&vec![b'a'; 1 << 20]);
        assert_eq!(
            decode(&bomb, None, Some("gzip"), 4096),
            Err(DecodeError::TooLarge { max_bytes: 4096 })
        );
        assert_eq!(
            decode(&[b'a'; 10], None, None, 4),
            Err(DecodeError::TooLarge { max_bytes: 4 })
        );
        let latin = vec![0xe9; 100];
        assert_eq!(
            decode(&latin, Some("text/plain; charset=windows-1252"), None, 150),
            Err(DecodeError::TooLarge { max_bytes: 150 })
        );
        assert_eq!(
            decode(b"x", None, Some("compress"), 64),
            Err(DecodeError::UnsupportedCoding {
                coding: "compress".into()
            })
        );
        assert_eq!(
            decode(b"\x1f\x8b\x08garbage", None, Some("gzip"), 64),
            Err(DecodeError::Undecodable)
        );
        assert_eq!(
            decode(b"", None, Some("identity"), 0)
                .expect("decodes")
                .text,
            ""
        );
    }
}
