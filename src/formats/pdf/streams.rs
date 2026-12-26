use std::borrow::Cow;

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use memchr::memmem;

use super::{breaks, unicode};
use crate::ParseError;
use crate::stop::{self, Stop};

const PROBE_BYTES: usize = 512;
const MAX_DICTIONARY_BYTES: usize = 512;

/// Corrects the character maps and page streams that pdf_oxide misreads, in place, so that no
/// other offset in the file moves.
pub(super) fn repaired<'a>(
    pdf: &'a [u8],
    stop: Option<&Stop>,
) -> Result<Cow<'a, [u8]>, ParseError> {
    let mut pdf = Cow::Borrowed(pdf);
    let mut inflate = Decompress::new(true);
    let mut maps = unicode::SEARCHED_BYTES;
    let mut pages = breaks::SEARCHED_BYTES;
    let mut at = 0;
    while let Some(found) = memmem::find(&pdf[at..], b"stream").filter(|_| maps + pages > 0) {
        stop::check(stop)?;
        let keyword = at + found;
        at = keyword + b"stream".len();
        let Some(start) = stream_data(&pdf, keyword) else {
            continue;
        };
        let data = &pdf[start..];
        let (probe, ..) = inflated(&mut inflate, data, PROBE_BYTES);
        let (length, packed) = if memmem::find(&probe, b"begincmap").is_some() {
            unicode::corrected(&mut inflate, data, &mut maps)
        } else {
            breaks::corrected(&mut inflate, data, &mut pages)
        };
        if let Some(packed) = packed {
            let space = &mut pdf.to_mut()[start..start + length];
            space[..packed.len()].copy_from_slice(&packed);
            space[packed.len()..].fill(0);
        }
        at = at.max(start + length);
    }
    Ok(pdf)
}

/// Where the data of a stream starts, when its dictionary could be a character map's or a
/// page's.
fn stream_data(pdf: &[u8], keyword: usize) -> Option<usize> {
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
