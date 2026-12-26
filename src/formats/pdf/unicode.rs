use flate2::Decompress;

use super::streams::{deflated, inflated};

const MAX_MAP_BYTES: usize = 4 << 20;
/// Inflated bytes of character maps read from one file. The maps after that stay as they are.
pub(super) const SEARCHED_BYTES: usize = 1 << 26;

/// The bytes that a character map takes in the file, and what to write there when pdf_oxide
/// misreads it. Word maps the one glyph of a mathematical letter, such as 𝜇, to that letter
/// twice, and pdf_oxide then drops the letter. Of a list that runs over several lines, it takes
/// every line for ranges of their own.
pub(super) fn corrected(
    inflate: &mut Decompress,
    data: &[u8],
    left: &mut usize,
) -> (usize, Option<Vec<u8>>) {
    if *left == 0 {
        return (0, None);
    }
    let (map, length, whole) = inflated(inflate, data, MAX_MAP_BYTES);
    *left = left.saturating_sub(map.len());
    if !whole {
        return (0, None);
    }
    (length, mended(&map).and_then(|map| deflated(&map, length)))
}

fn mended(map: &[u8]) -> Option<Vec<u8>> {
    let halved = halved(map);
    joined(halved.as_deref().unwrap_or(map)).or(halved)
}

/// The map with every list on one line, or nothing when they already are.
fn joined(map: &[u8]) -> Option<Vec<u8>> {
    let mut listed = false;
    let out: Vec<u8> = map
        .iter()
        .copied()
        .filter(|byte| {
            listed = *byte == b'[' || listed && *byte != b']';
            !(listed && matches!(byte, b'\n' | b'\r'))
        })
        .collect();
    (out.len() < map.len()).then_some(out)
}

/// The map with every `<D835DF07D835DF07>` written as `<D835DF07>`, or nothing when it has none.
fn halved(map: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(map.len());
    let mut copied = 0;
    for open in memchr::memchr_iter(b'<', map) {
        let Some((letter, rest)) = map[open + 1..].split_at_checked(8) else {
            break;
        };
        if surrogates(letter)
            && rest.len() > 8
            && rest[..8].eq_ignore_ascii_case(letter)
            && rest[8] == b'>'
        {
            out.extend_from_slice(&map[copied..open + 9]);
            copied = open + 17;
        }
    }
    (copied > 0).then(|| {
        out.extend_from_slice(&map[copied..]);
        out
    })
}

fn surrogates(hex: &[u8]) -> bool {
    let half = |hex: &[u8], third: &[u8]| {
        hex[0].eq_ignore_ascii_case(&b'd')
            && third.contains(&hex[1].to_ascii_lowercase())
            && hex.iter().all(u8::is_ascii_hexdigit)
    };
    half(&hex[..4], b"89ab") && half(&hex[4..], b"cdef")
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::super::streams::repaired;
    use super::*;

    #[test]
    fn halves_only_letters_written_twice() {
        let map = b"<01> <D835DF07D835DF07>\n<02> <00660069>\n<03> <d835df41D835DF41>\n<04> <D835DF07D835DF08>";
        assert_eq!(
            halved(map).unwrap(),
            b"<01> <D835DF07>\n<02> <00660069>\n<03> <d835df41>\n<04> <D835DF07D835DF08>"
        );
        assert_eq!(halved(b"<01> <2212>"), None);
        assert_eq!(halved(b"<01> <D835DF07D835DF07"), None);
    }

    #[test]
    fn joins_the_lines_of_a_list_and_no_others() {
        let map = b"1 beginbfrange\n<01><04>[<0061>\n<0062><0063>\r\n<0064>]\n<05><06><0065>\nend";
        assert_eq!(
            mended(map).unwrap(),
            b"1 beginbfrange\n<01><04>[<0061><0062><0063><0064>]\n<05><06><0065>\nend"
        );
        assert_eq!(mended(b"<01><02>[<0061><0062>]\n<03><03><0063>"), None);
    }

    #[test]
    fn leaves_other_files_as_they_are() {
        for pdf in [
            &b""[..],
            b"stream",
            b"1 0 obj << /Filter /FlateDecode >> stream\n",
            b"1 0 obj << /Filter /FlateDecode >> stream\nnot zlib endstream",
        ] {
            assert!(matches!(repaired(pdf, None), Ok(Cow::Borrowed(same)) if same == pdf));
        }
    }

    #[test]
    fn maps_that_each_run_through_the_rest_of_the_file_are_read_once_over() {
        let object = b"begincmap 1 0 obj << /Filter /FlateDecode >> stream\n\x78\x01";
        let length = object.len() as u16;
        let mut pdf = object.to_vec();
        for _ in 0..100_000 {
            pdf.push(0);
            pdf.extend(length.to_le_bytes());
            pdf.extend((!length).to_le_bytes());
            pdf.extend(object);
        }
        let start = std::time::Instant::now();
        assert!(matches!(repaired(&pdf, None), Ok(Cow::Borrowed(_))));
        assert!(start.elapsed().as_secs() < 20);
    }
}
