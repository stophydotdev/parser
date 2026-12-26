use std::borrow::Cow;
use std::io::Read;

use flate2::read::ZlibDecoder;
use memchr::memmem;

const TREE_KEY: &[u8] = b"/StructTreeRoot";
const HIDDEN_KEY: &[u8] = b"/StructTreeNone";
const REPLACEMENT_TEXT: &[u8] = b"ActualText";
const OBJECT_STREAM: &[u8] = b"/ObjStm";
/// The farthest a name is searched for the ends of its object.
const DICTIONARY_BYTES: usize = 1024;
/// Copies worth opening when each reads a kept tree, which can take longer than its pages.
const TREE_COPIES: usize = 2;
/// Trees looked at, so a file of nothing but their names stays quick to refuse.
const MAX_KEYS: usize = 16;
/// Object streams past this inflated size are not searched, and the tree is kept.
const SEARCHED_BYTES: usize = 1 << 26;

/// Hides a tagged PDF's structure tree when the tree holds no replacement text. pdf_oxide reads
/// the whole tree before the first page's text only to find `/ActualText`, which takes longer
/// than reading the pages. The tree stays whenever a search cannot rule that text out.
///
/// Also returns the most copies worth opening.
pub(super) fn without_unused_tree(mut pdf: Cow<'_, [u8]>) -> (Cow<'_, [u8]>, usize) {
    let keys = catalog_keys(&pdf);
    if keys.is_empty() {
        return (pdf, usize::MAX);
    }
    if may_replace_text(&pdf) {
        return (pdf, TREE_COPIES);
    }
    let hidden = pdf.to_mut();
    for key in keys {
        hidden[key..key + TREE_KEY.len()].copy_from_slice(HIDDEN_KEY);
    }
    (pdf, usize::MAX)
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
    let before = &pdf[from..from + start];
    let number = before
        .iter()
        .rposition(|byte| !byte.is_ascii_digit() && *byte != b' ')
        .map_or(before, |end| &before[end + 1..])
        .trim_ascii();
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

/// Reads each object stream once, continuing after its data, so the time stays linear.
fn may_replace_text(pdf: &[u8]) -> bool {
    if memmem::find(pdf, REPLACEMENT_TEXT).is_some() || memmem::find(pdf, b"/Encrypt").is_some() {
        return true;
    }
    let mut left = SEARCHED_BYTES;
    let mut objects = Vec::new();
    let mut from = 0;
    while let Some(found) = memmem::find(&pdf[from..], OBJECT_STREAM) {
        let Some((entries, stop)) = dictionary(pdf, from + found, b"stream") else {
            return true;
        };
        let data = pdf[stop + b"stream".len()..].trim_ascii_start();
        objects.clear();
        let mut decoder = ZlibDecoder::new(data);
        let read = decoder.by_ref().take(left as u64).read_to_end(&mut objects);
        left -= objects.len();
        if read.is_err()
            || left == 0
            || memmem::find(entries, b"/DecodeParms").is_some()
            || memmem::find(&objects, REPLACEMENT_TEXT).is_some()
        {
            return true;
        }
        from = pdf.len() - data.len() + decoder.total_in() as usize;
    }
    false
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

    fn is_hidden(pdf: &[u8]) -> bool {
        matches!(without_unused_tree(Cow::Borrowed(pdf)).0, Cow::Owned(_))
    }

    #[test]
    fn hides_a_tree_without_replacement_text() {
        let pdf = with_objects("/Type /ObjStm", "<</S /P /K 1>>");
        let (hidden, _) = without_unused_tree(Cow::Borrowed(&pdf));
        assert_eq!(hidden.len(), pdf.len());
        assert!(memmem::find(&hidden, b"/StructTreeNone 9 0 R").is_some());
    }

    #[test]
    fn keeps_a_tree_that_may_hold_replacement_text() {
        let text = "<</S /Span /ActualText (fi)>>";
        assert!(!is_hidden(&with_objects("/Type /ObjStm", text)));
        assert!(!is_hidden(
            format!("{CATALOG}2 0 obj {text} endobj").as_bytes()
        ));
        assert!(!is_hidden(&with_objects(
            "/DecodeParms 3 0 R /Type /ObjStm",
            ""
        )));
        assert!(!is_hidden(
            format!("{CATALOG}trailer <</Encrypt 4 0 R>>").as_bytes()
        ));
        let unreadable = "2 0 obj <</Type /ObjStm>> stream\nplain endstream";
        assert!(!is_hidden(format!("{CATALOG}{unreadable}").as_bytes()));
    }

    #[test]
    fn leaves_the_same_words_in_page_text_alone() {
        let page = "3 0 obj <</Length 40>> stream\n(/Catalog /StructTreeRoot) Tj endstream endobj";
        assert!(!is_hidden(page.as_bytes()));
        let both = format!("{CATALOG}{page}");
        let (hidden, _) = without_unused_tree(Cow::Borrowed(both.as_bytes()));
        assert!(hidden.ends_with(page.as_bytes()));
    }

    #[test]
    fn leaves_a_title_that_names_the_keys_alone() {
        let info = "7 0 obj <</Title (Linking /Catalog to /StructTreeRoot)>> endobj";
        let pdf = format!("{CATALOG}{info}");
        let (hidden, _) = without_unused_tree(Cow::Borrowed(pdf.as_bytes()));
        assert!(matches!(hidden, Cow::Owned(_)));
        assert!(hidden.ends_with(info.as_bytes()));
    }

    #[test]
    fn reads_a_stream_named_many_times_once() {
        let names = "/ObjStm ".repeat(100);
        let mut pdf = with_objects(&names, "<</S /P>>");
        for _ in 0..3 {
            pdf.extend_from_within(..);
        }
        assert!(is_hidden(&pdf));
        pdf.extend(with_objects("/Type /ObjStm", "/ActualText (fi)"));
        assert!(!is_hidden(&pdf));
    }
}
