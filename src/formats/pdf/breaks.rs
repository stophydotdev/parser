use flate2::Decompress;
use memchr::memmem;

use super::streams::{deflated, inflated};

/// Page streams up to this size are read from start to end, whatever their line breaks.
const WHOLE_BYTES: usize = 256 << 10;
/// Streams packed smaller than this are taken to be shorter than that.
const PACKED_BYTES: usize = 8 << 10;
/// The longest line whose marked content is taken to start it without a rewrite.
const LINE_BYTES: usize = 512;
const MAX_CONTENT_BYTES: usize = 16 << 20;
/// Inflated bytes of page streams looked at in one file. The streams after that stay as they are.
pub(super) const SEARCHED_BYTES: usize = 1 << 28;

/// The bytes that a page stream takes in the file, and what to write there when pdf_oxide would
/// misplace its text. It starts to read long page streams at the line that marked content begins
/// on. When that line begins amid the numbers of an earlier operator, the text lands elsewhere
/// on the page. This moves such line breaks in front of the marked content.
pub(super) fn corrected(
    inflate: &mut Decompress,
    data: &[u8],
    left: &mut usize,
) -> (usize, Option<Vec<u8>>) {
    if *left == 0 {
        return (0, None);
    }
    let Some(length) = memmem::find(data, b"endstream") else {
        *left = 0;
        return (0, None);
    };
    if length < PACKED_BYTES {
        return (length, None);
    }
    let (mut content, packed, whole) = inflated(inflate, &data[..length], MAX_CONTENT_BYTES);
    *left = left.saturating_sub(content.len());
    if !whole || content.len() <= WHOLE_BYTES || starts_lines(&content) || !moved(&mut content) {
        return (length, None);
    }
    (packed, deflated(&content, packed))
}

/// Whether every marked content operator already has its operands, and nothing before them, on
/// its line.
fn starts_lines(content: &[u8]) -> bool {
    [b"BDC", b"BMC"].iter().all(|operator| {
        memmem::find_iter(content, operator).all(|at| {
            let near = &content[at.saturating_sub(LINE_BYTES)..at];
            let Some(line_break) = memchr::memrchr2(b'\n', b'\r', near) else {
                return false;
            };
            let line = &near[line_break + 1..];
            let count = |bracket| memchr::memchr_iter(bracket, line).count();
            line.starts_with(b"/") && count(b'<') == count(b'>')
        })
    })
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
    use super::super::streams::repaired;
    use super::{moved, starts_lines};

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
        assert_eq!(repaired(pdf.as_slice(), None).unwrap(), pdf.as_slice());
        assert!(start.elapsed().as_secs() < 10);
    }

    #[test]
    fn a_stopped_search_of_page_streams_returns_stopped() {
        let stop = crate::Stop::new();
        stop.stop();
        let pdf = b"1 0 obj << /Filter /FlateDecode >> stream\n";
        let searched = repaired(pdf.as_slice(), Some(&stop));
        assert_eq!(searched, Err(crate::ParseError::Stopped));
    }

    #[test]
    fn only_marked_content_amid_a_line_needs_a_rewrite() {
        assert!(starts_lines(b"q\n/P <</MCID 0>> BDC\nBT ET\nEMC\n/A BMC\n"));
        assert!(starts_lines(b"BT (text) Tj ET"));
        assert!(!starts_lines(b"1 0 0 1\n5 6 cm /P <</MCID 0>> BDC"));
        assert!(!starts_lines(b"q\n/P <<\n/MCID 0>> BDC"));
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
