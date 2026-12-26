use std::borrow::Cow;

use flate2::Decompress;
use memchr::memmem;

use super::unicode::{deflated, inflated, stream_data};

/// Page streams up to this size are read from start to end, whatever their line breaks.
const WHOLE_BYTES: usize = 256 << 10;
/// Streams packed smaller than this are taken to be shorter than that.
const PACKED_BYTES: usize = 8 << 10;
const MAX_CONTENT_BYTES: usize = 16 << 20;
/// Inflated bytes of page streams looked at in one file. The streams after that stay as they are.
const SEARCHED_BYTES: usize = 1 << 28;

/// In long page streams pdf_oxide starts to read at the line that marked content begins on. When
/// that line begins amid the numbers of an earlier operator, the text lands elsewhere on the
/// page. This moves such line breaks in front of the marked content, in place, so that no
/// offset in the file moves.
pub(super) fn repaired(mut pdf: Cow<[u8]>) -> Cow<[u8]> {
    let mut inflate = Decompress::new(true);
    let mut left = SEARCHED_BYTES;
    let mut at = 0;
    while let Some(found) = memmem::find(&pdf[at..], b"stream").filter(|_| left > 0) {
        let keyword = at + found;
        at = keyword + b"stream".len();
        let Some(start) = stream_data(&pdf, keyword) else {
            continue;
        };
        let Some(length) = memmem::find(&pdf[start..], b"endstream") else {
            break;
        };
        at = start + length;
        if length < PACKED_BYTES {
            continue;
        }
        let packed = &pdf[start..start + length];
        let (mut content, length, whole) = inflated(&mut inflate, packed, MAX_CONTENT_BYTES);
        left = left.saturating_sub(content.len());
        if !whole || content.len() <= WHOLE_BYTES || !moved(&mut content) {
            continue;
        }
        if let Some(packed) = deflated(&content, length) {
            let space = &mut pdf.to_mut()[start..start + length];
            space[..packed.len()].copy_from_slice(&packed);
            space[packed.len()..].fill(0);
        }
    }
    pdf
}

/// Starts a line at the first operand of every marked content operator and nowhere else, up to
/// the first inline image. Whether that changed anything.
fn moved(content: &mut [u8]) -> bool {
    let mut changed = false;
    let mut nested = 0_usize;
    let mut first = None;
    let mut at = 0;
    while let Some(&byte) = content.get(at) {
        let start = at;
        at += 1;
        match byte {
            b'\n' | b'\r' => {
                content[start] = b' ';
                changed = true;
                continue;
            }
            byte if byte.is_ascii_whitespace() => continue,
            b'%' => {
                at += memchr::memchr2(b'\n', b'\r', &content[at..])
                    .map_or(content.len(), |end| end + 1);
                continue;
            }
            b'(' => at = string_end(content, at),
            b'[' | b'<' => nested += 1,
            b']' | b'>' => nested = nested.saturating_sub(1),
            _ => {
                let end = content[at..].iter().position(|byte| ends_token(*byte));
                at = end.map_or(content.len(), |end| at + end);
            }
        }
        let token = &content[start..at.min(content.len())];
        if nested > 0 || !token[0].is_ascii_alphabetic() {
            first = first.or(Some(start));
            continue;
        }
        if token == b"ID" {
            break;
        }
        if matches!(token, b"BDC" | b"BMC")
            && let Some(before) = first.and_then(|first: usize| first.checked_sub(1))
            && content[before] == b' '
        {
            content[before] = b'\n';
            changed = true;
        }
        first = None;
    }
    changed
}

fn string_end(content: &[u8], mut at: usize) -> usize {
    let mut depth = 1;
    while depth > 0
        && let Some(byte) = content.get(at)
    {
        match byte {
            b'\\' => at += 1,
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    at
}

fn ends_token(byte: u8) -> bool {
    byte.is_ascii_whitespace() || b"()<>[]{}/%".contains(&byte)
}

#[cfg(test)]
mod tests {
    use super::{moved, repaired};

    fn after(content: &str) -> String {
        let mut bytes = content.as_bytes().to_vec();
        moved(&mut bytes);
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn a_line_starts_at_the_marked_content_and_not_amid_its_operands() {
        for (content, expected) in [
            (
                "1 0 0 1 0.25\n0 cm /P << /MCID 1 >> BDC\nBT ET",
                "1 0 0 1 0.25 0 cm\n/P << /MCID 1 >> BDC BT ET",
            ),
            (
                "0 cm /Span <</A <</B true>>\n>>\nBDC",
                "0 cm\n/Span <</A <</B true>> >> BDC",
            ),
            ("0 cm /OC /Layer BDC", "0 cm\n/OC /Layer BDC"),
            ("/Fm0 Do /Artifact BMC", "/Fm0 Do\n/Artifact BMC"),
            (
                "[(a) 1]TJ /P <</MCID 2>>BDC",
                "[(a) 1]TJ\n/P <</MCID 2>>BDC",
            ),
        ] {
            assert_eq!(after(content), expected);
        }
    }

    #[test]
    fn many_streams_without_an_end_are_not_each_searched_to_the_end_of_the_file() {
        let object = b"1 0 obj << /Filter /FlateDecode >> stream\n";
        let pdf = object.repeat(200_000);
        let start = std::time::Instant::now();
        assert_eq!(repaired(pdf.as_slice().into()), pdf.as_slice());
        assert!(start.elapsed().as_secs() < 10);
    }

    #[test]
    fn strings_comments_and_inline_images_stay_as_they_are() {
        for content in [
            "0 cm\n/Span <</ActualText (a\nb\\)\n)>> BDC",
            "0 % /P BMC\n0 cm",
            "(\n/P BDC",
            "BI /W 1 ID \n /P BMC",
        ] {
            assert_eq!(after(content), content);
        }
    }
}
