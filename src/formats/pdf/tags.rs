use std::io::Read;

use flate2::read::ZlibDecoder;
use memchr::memmem;

const TREE_KEY: &[u8] = b"/StructTreeRoot";
const HIDDEN_KEY: &[u8] = b"/StructTreeNone";
const REPLACEMENT_TEXT: &[u8] = b"/ActualText";
const OBJECT_STREAM: &[u8] = b"/ObjStm";
/// The farthest a name is searched for the ends of its object.
const DICTIONARY_BYTES: usize = 1024;
/// Trees looked at, so a file of nothing but their names stays quick to refuse.
const MAX_KEYS: usize = 16;
/// Object streams past this inflated size are not searched, and the tree is kept.
const SEARCHED_BYTES: usize = 1 << 28;
/// One object stream larger than this is not searched, and the tree is kept.
const STREAM_BYTES: usize = 1 << 25;

/// Where a tagged PDF names its structure tree, and the objects that may hold `/ActualText`.
///
/// pdf_oxide reads the whole tree before the first page's text only to find that text, which
/// takes more memory and time than all the pages. So the tree is hidden from it, and the text
/// is read from these objects alone.
#[derive(Default)]
pub(super) struct Tags {
    keys: Vec<usize>,
    pub holders: Vec<u32>,
    /// Whether the tree stays, because its objects cannot be searched.
    pub kept: bool,
}

impl Tags {
    pub(super) fn find(pdf: &[u8]) -> Self {
        let keys = catalog_keys(pdf);
        if keys.is_empty() {
            return Self::default();
        }
        match holders(pdf) {
            Some(holders) => Self {
                keys,
                holders,
                kept: false,
            },
            None => Self {
                kept: true,
                ..Self::default()
            },
        }
    }

    /// Makes pdf_oxide see a copy of the file as untagged.
    pub(super) fn hide(&self, pdf: &mut [u8]) {
        for &key in &self.keys {
            pdf[key..key + TREE_KEY.len()].copy_from_slice(HIDDEN_KEY);
        }
    }
}

/// Where an uncompressed catalog names the structure tree.
fn catalog_keys(pdf: &[u8]) -> Vec<usize> {
    memmem::find_iter(pdf, TREE_KEY)
        .take(MAX_KEYS)
        .filter(|&key| {
            dictionary(pdf, key, b"endobj").is_some_and(|(object, _)| {
                memmem::find(object, b"stream").is_none() && is_root(pdf, key, object)
            })
        })
        .collect()
}

/// Whether the file names the object around `key` as its root.
fn is_root(pdf: &[u8], key: usize, object: &[u8]) -> bool {
    let from = key.saturating_sub(DICTIONARY_BYTES);
    let Some(start) = memmem::rfind(&pdf[from..key], b" obj") else {
        return false;
    };
    let number = heading(&pdf[from..from + start]);
    let root = [b"/Root ", number, b" R"].concat();
    !number.is_empty()
        && memmem::find(object, b"/Catalog").is_some()
        && memmem::find(pdf, &root).is_some()
}

/// The bytes from the start of the object around `at` to the next `end`, and where they stop.
fn dictionary<'a>(pdf: &'a [u8], at: usize, end: &[u8]) -> Option<(&'a [u8], usize)> {
    let from = at.saturating_sub(DICTIONARY_BYTES);
    let to = pdf.len().min(at + DICTIONARY_BYTES);
    let start = from + memmem::rfind(&pdf[from..at], b" obj")?;
    let stop = at + memmem::find(&pdf[at..to], end)?;
    Some((&pdf[start..stop], stop))
}

/// The object and generation number that end `before`, which stops where `obj` starts.
fn heading(before: &[u8]) -> &[u8] {
    let from = before
        .iter()
        .rposition(|byte| !byte.is_ascii_digit() && *byte != b' ')
        .map_or(0, |end| end + 1);
    before[from..].trim_ascii()
}

/// The first number in `text`.
fn number(text: &[u8]) -> Option<usize> {
    let text = text.trim_ascii_start();
    let end = text.iter().position(|byte| !byte.is_ascii_digit());
    let digits = &text[..end.unwrap_or(text.len())];
    std::str::from_utf8(digits).ok()?.parse().ok()
}

fn object_number(text: &[u8]) -> Option<u32> {
    number(text).and_then(|number| number.try_into().ok())
}

/// The objects that name replacement text, or nothing when a part cannot be searched.
/// Reads each object stream once, continuing after its data, so the time stays linear.
fn holders(pdf: &[u8]) -> Option<Vec<u32>> {
    let mut holders = plain_holders(pdf);
    let mut left = SEARCHED_BYTES;
    let mut objects = Vec::new();
    let mut from = 0;
    while let Some(found) = memmem::find(&pdf[from..], OBJECT_STREAM) {
        let (entries, stop) = dictionary(pdf, from + found, b"stream")?;
        let data = pdf[stop + b"stream".len()..].trim_ascii_start();
        objects.clear();
        let mut decoder = ZlibDecoder::new(data);
        let most = left.min(STREAM_BYTES);
        let read = decoder.by_ref().take(most as u64).read_to_end(&mut objects);
        if read.is_err()
            || objects.len() == most
            || memmem::find(entries, b"/DecodeParms").is_some()
        {
            return None;
        }
        left -= objects.len();
        packed_holders(entries, &objects, &mut holders)?;
        from = pdf.len() - data.len() + decoder.total_in() as usize;
    }
    holders.sort_unstable();
    holders.dedup();
    Some(holders)
}

/// Objects outside object streams that name replacement text.
fn plain_holders(pdf: &[u8]) -> Vec<u32> {
    let mut starts = memmem::find_iter(pdf, b" obj").peekable();
    let mut last = None;
    memmem::find_iter(pdf, REPLACEMENT_TEXT)
        .filter_map(|at| {
            while let Some(start) = starts.next_if(|&start| start < at) {
                last = Some(start);
            }
            let start = last?;
            object_number(heading(&pdf[start.saturating_sub(24)..start]))
        })
        .collect()
}

/// Objects of one object stream that name replacement text. The stream starts with pairs of an
/// object's number and where it starts after `/First`.
fn packed_holders(entries: &[u8], objects: &[u8], holders: &mut Vec<u32>) -> Option<()> {
    let mut found = memmem::find_iter(objects, REPLACEMENT_TEXT).peekable();
    if found.peek().is_none() {
        return Some(());
    }
    let key = memmem::find(entries, b"/First")?;
    let first = number(&entries[key + b"/First".len()..])?;
    let mut header = objects
        .get(..first)?
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .map(object_number);
    let mut starts = Vec::new();
    while let (Some(object), Some(start)) = (header.next(), header.next()) {
        starts.push((first + start? as usize, object?));
    }
    starts.sort_unstable();
    for at in found {
        let after = starts.partition_point(|&(start, _)| start <= at);
        holders.push(starts.get(after.checked_sub(1)?)?.1);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};

    use super::*;

    const CATALOG: &str =
        "trailer <</Root 1 0 R>>\n1 0 obj <</Type /Catalog /StructTreeRoot 9 0 R>> endobj\n";

    fn with_objects(dictionary: &str, objects: &str) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(objects.as_bytes()).unwrap();
        let mut pdf = format!("{CATALOG}2 0 obj <<{dictionary}>>\nstream\r\n").into_bytes();
        pdf.extend(encoder.finish().unwrap());
        pdf.extend(b"\r\nendstream endobj");
        pdf
    }

    /// The file with its tree hidden, and its holders, or nothing when the tree is kept.
    fn hidden(pdf: &[u8]) -> Option<(Vec<u8>, Vec<u32>)> {
        let tags = Tags::find(pdf);
        let mut hidden = pdf.to_vec();
        tags.hide(&mut hidden);
        (hidden != pdf).then_some((hidden, tags.holders))
    }

    #[test]
    fn hides_a_tree_and_names_the_objects_with_replacement_text() {
        let pdf = with_objects("/Type /ObjStm", "7 0 <</S /P /K 1>>");
        let (copy, holders) = hidden(&pdf).unwrap();
        assert!(memmem::find(&copy, b"/StructTreeNone 9 0 R").is_some());
        assert!(holders.is_empty());
        let first = "<</S /P /K 1>> ";
        let packed = format!("7 0 8 {} {first}<</S /Span /ActualText (fi)>>", first.len());
        let mut pdf = with_objects("/Type /ObjStm /N 2 /First 9", &packed);
        pdf.extend(b"\n30 0 obj <</S /Span /ActualText (fl)>> endobj");
        assert_eq!(hidden(&pdf).unwrap().1, [8, 30]);
    }

    #[test]
    fn keeps_a_tree_whose_objects_cannot_be_searched() {
        let text = "<</S /Span /ActualText (fi)>>";
        assert!(hidden(&with_objects("/Type /ObjStm", text)).is_none());
        assert!(hidden(&with_objects("/DecodeParms 3 0 R /Type /ObjStm", "")).is_none());
        let unreadable = "2 0 obj <</Type /ObjStm>> stream\nplain endstream";
        assert!(hidden(format!("{CATALOG}{unreadable}").as_bytes()).is_none());
    }

    #[test]
    fn leaves_the_same_words_in_page_text_alone() {
        let page = "3 0 obj <</Length 40>> stream\n(/Catalog /StructTreeRoot) Tj endstream endobj";
        assert!(hidden(page.as_bytes()).is_none());
        let both = format!("{CATALOG}{page}");
        assert!(
            hidden(both.as_bytes())
                .unwrap()
                .0
                .ends_with(page.as_bytes())
        );
    }

    #[test]
    fn leaves_a_title_that_names_the_keys_alone() {
        let info = "7 0 obj <</Title (Linking /Catalog to /StructTreeRoot)>> endobj";
        let pdf = format!("{CATALOG}{info}");
        assert!(hidden(pdf.as_bytes()).unwrap().0.ends_with(info.as_bytes()));
    }

    #[test]
    fn reads_a_stream_named_many_times_once() {
        let names = "/ObjStm ".repeat(100);
        let mut pdf = with_objects(&names, "<</S /P>>");
        for _ in 0..3 {
            pdf.extend_from_within(..);
        }
        assert!(hidden(&pdf).is_some());
    }
}
