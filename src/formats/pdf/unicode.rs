use std::borrow::Cow;

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use memchr::memmem;

const PROBE_BYTES: usize = 512;
const MAX_MAP_BYTES: usize = 4 << 20;
/// Inflated bytes of character maps read from one file. The maps after that stay as they are.
const SEARCHED_BYTES: usize = 1 << 26;
const MAX_DICTIONARY_BYTES: usize = 512;

/// Corrects the character maps that pdf_oxide misreads, in place, so that no other offset in
/// the file moves. Word maps the one glyph of a mathematical letter, such as 𝜇, to that letter
/// twice, and pdf_oxide then drops the letter. Of a list that runs over several lines, it takes
/// every line for ranges of their own.
pub(super) fn repaired(pdf: &[u8]) -> Cow<'_, [u8]> {
    let mut pdf = Cow::Borrowed(pdf);
    let mut inflate = Decompress::new(true);
    let mut left = SEARCHED_BYTES;
    let mut at = 0;
    while let Some(found) = memmem::find(&pdf[at..], b"stream").filter(|_| left > 0) {
        let keyword = at + found;
        at = keyword + b"stream".len();
        let Some(start) = stream_data(&pdf, keyword) else {
            continue;
        };
        let (probe, ..) = inflated(&mut inflate, &pdf[start..], PROBE_BYTES);
        if memmem::find(&probe, b"begincmap").is_none() {
            continue;
        }
        let (map, length, whole) = inflated(&mut inflate, &pdf[start..], MAX_MAP_BYTES);
        left = left.saturating_sub(map.len());
        if !whole {
            continue;
        }
        if let Some(packed) = mended(&map).and_then(|map| deflated(&map, length)) {
            let space = &mut pdf.to_mut()[start..start + length];
            space[..packed.len()].copy_from_slice(&packed);
            space[packed.len()..].fill(0);
        }
        at = start + length;
    }
    pdf
}

/// Where the data of a stream starts, when its dictionary could be a character map's or a
/// page's.
pub(super) fn stream_data(pdf: &[u8], keyword: usize) -> Option<usize> {
    let head = &pdf[keyword.saturating_sub(MAX_DICTIONARY_BYTES)..keyword];
    if !head.trim_ascii_end().ends_with(b">>") {
        return None;
    }
    let dictionary = &head[memmem::rfind(head, b" obj")?..];
    if memmem::find(dictionary, b"/FlateDecode").is_none()
        || [&b"/Subtype"[..], b"/Length1", b"/ObjStm", b"/XRef"]
            .iter()
            .any(|other| memmem::find(dictionary, other).is_some())
    {
        return None;
    }
    let data = &pdf[keyword + b"stream".len()..];
    let line_end = if data.starts_with(b"\r\n") {
        2
    } else {
        usize::from(data.starts_with(b"\n"))
    };
    (line_end > 0).then(|| pdf.len() - data.len() + line_end)
}

/// About `limit` bytes of a zlib stream, how many bytes of the input they came from, and
/// whether they are all of it.
pub(super) fn inflated(
    inflate: &mut Decompress,
    input: &[u8],
    limit: usize,
) -> (Vec<u8>, usize, bool) {
    inflate.reset(true);
    let mut out = Vec::with_capacity(limit.min(16 * PROBE_BYTES));
    let whole = loop {
        let read = usize::try_from(inflate.total_in()).unwrap_or(input.len());
        let before = out.len();
        let status = inflate.decompress_vec(&input[read..], &mut out, FlushDecompress::None);
        let full = out.len() == out.capacity();
        match status {
            Ok(Status::StreamEnd) => break true,
            Ok(Status::Ok) if out.len() < limit && (full || out.len() > before) => {}
            _ => break false,
        }
        if full {
            out.reserve(out.len());
        }
    };
    let read = usize::try_from(inflate.total_in()).unwrap_or(input.len());
    (out, read, whole)
}

pub(super) fn deflated(map: &[u8], room: usize) -> Option<Vec<u8>> {
    let mut packed = Vec::with_capacity(room);
    let status = Compress::new(Compression::best(), true)
        .compress_vec(map, &mut packed, FlushCompress::Finish)
        .ok()?;
    (status == Status::StreamEnd).then_some(packed)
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
            assert!(matches!(repaired(pdf), Cow::Borrowed(same) if same == pdf));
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
        assert!(matches!(repaired(&pdf), Cow::Borrowed(_)));
        assert!(start.elapsed().as_secs() < 20);
    }
}
