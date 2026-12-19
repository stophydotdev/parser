use std::borrow::Cow;

use memchr::{memchr, memchr3};

use super::{Format, text};
use crate::{Document, Page, ParseError, ParseOptions, render};

/// Data rows on each page. Every page repeats the header row.
const ROWS_PER_PAGE: usize = 1_000;
const DELIMITERS: [u8; 4] = *b",;\t|";
const SAMPLE_BYTES: usize = 64 << 10;
const SAMPLE_RECORDS: usize = 100;
const SNIFF_RECORDS: usize = 3;

type Row<'a> = Vec<Cow<'a, str>>;

/// Identifies plain text whose rows agree on a field count of two or more.
pub(super) fn sniff(bytes: &[u8]) -> Option<Format> {
    let sample = bytes.get(..SAMPLE_BYTES).unwrap_or(bytes);
    let body = sample.strip_prefix(b"\xef\xbb\xbf").unwrap_or(sample);
    let first = body.iter().find(|byte| !byte.is_ascii_whitespace())?;
    let binary = body
        .iter()
        .any(|&byte| byte < b' ' && !matches!(byte, b'\t' | b'\n' | b'\r'));
    if binary || matches!(first, b'<' | b'{' | b'[') {
        return None;
    }
    let fit = best_fit(&String::from_utf8_lossy(body))?;
    let table = fit.records >= SNIFF_RECORDS && fit.consistent * 10 >= fit.records * 9;
    let format = if fit.delimiter == b'\t' {
        Format::Tsv
    } else {
        Format::Csv
    };
    table.then_some(format)
}

/// Converts delimited text to Markdown tables of up to [`ROWS_PER_PAGE`] data rows per page.
/// The first nonblank row is the header.
pub(super) fn extract(
    bytes: &[u8],
    options: ParseOptions,
    format: Format,
) -> Result<Document, ParseError> {
    let bytes = text::without_bom(bytes);
    let text = text::decode(&bytes);
    let delimiter = match format {
        Format::Tsv => b'\t',
        _ => best_fit(&text).map_or(b',', |fit| fit.delimiter),
    };
    let requested = |number| {
        options
            .pages
            .as_ref()
            .is_none_or(|range| range.contains(&number))
    };
    let mut rows =
        records(&text, delimiter).filter(|row| row.iter().any(|field| !field.is_empty()));
    let Some(header) = rows.next() else {
        super::wanted(options.pages, 0)?;
        return Ok(Document::new(0, Vec::new()));
    };
    let (mut pages, mut page_rows, mut total) = (Vec::new(), Vec::new(), 1);
    let mut padding = render::MAX_TABLE_CELLS;
    for (index, row) in rows.enumerate() {
        if index.is_multiple_of(ROWS_PER_PAGE) {
            crate::stop::check(options.stop.as_ref())?;
        }
        let number = index / ROWS_PER_PAGE + 1;
        if number > total && requested(total) {
            pages.push(page(total, &header, &mut page_rows, &mut padding)?);
        }
        total = number;
        if requested(number) {
            page_rows.push(row);
        }
    }
    if requested(total) {
        pages.push(page(total, &header, &mut page_rows, &mut padding)?);
    }
    super::wanted(options.pages, total)?;
    Ok(Document::new(total, pages))
}

/// Writes one page's table. Every page repeats the header, so a wide header pads the short
/// rows of every page; `padding` is the empty cells the rest of the document may still add.
fn page(
    number: usize,
    header: &[Cow<'_, str>],
    rows: &mut Vec<Row<'_>>,
    padding: &mut usize,
) -> Result<Page, ParseError> {
    let columns = rows.iter().map(Vec::len).fold(header.len(), usize::max);
    let table: Vec<&[Cow<'_, str>]> = std::iter::once(header)
        .chain(rows.iter().map(Vec::as_slice))
        .collect();
    let present: usize = table.iter().map(|row| row.len()).sum();
    let added = table.len().saturating_mul(columns).saturating_sub(present);
    *padding = padding.checked_sub(added).ok_or(ParseError::TooLarge)?;
    let mut markdown = String::new();
    render::table(
        &mut markdown,
        table.iter().map(|row| row.iter().map(AsRef::as_ref)),
        columns,
    )?;
    rows.clear();
    Ok(Page::new(number, markdown))
}

struct Fit {
    delimiter: u8,
    records: usize,
    consistent: usize,
    width: usize,
}

/// The delimiter that splits the start of the text into the most uniform rows of two or more
/// fields, preferring the earlier delimiter in [`DELIMITERS`] on a tie.
fn best_fit(text: &str) -> Option<Fit> {
    let end = text.floor_char_boundary(SAMPLE_BYTES);
    let sample = text.get(..end).unwrap_or(text);
    DELIMITERS
        .into_iter()
        .map(|delimiter| fit(sample, delimiter, end == text.len()))
        .filter(|fit| fit.width >= 2)
        .reduce(|best, fit| {
            let better = (fit.consistent, fit.width) > (best.consistent, best.width);
            if better { fit } else { best }
        })
}

fn fit(sample: &str, delimiter: u8, complete: bool) -> Fit {
    let mut widths: Vec<usize> = records(sample, delimiter)
        .filter(|row| !matches!(row.as_slice(), [field] if field.is_empty()))
        .take(SAMPLE_RECORDS)
        .map(|row| row.len())
        .collect();
    if !complete {
        widths.pop();
    }
    let records = widths.len();
    widths.sort_unstable();
    let (consistent, width) = widths
        .chunk_by(|a, b| a == b)
        .map(|run| (run.len(), run.first().copied().unwrap_or(0)))
        .max()
        .unwrap_or_default();
    Fit {
        delimiter,
        records,
        consistent,
        width,
    }
}

#[derive(PartialEq, Eq)]
enum End {
    Field,
    Record,
}

/// Splits text into rows of trimmed fields, copying only fields that need unescaping. A quote
/// opens a quoted field only at the start of a field, a quote that never closes is text, and
/// line breaks and tabs inside quotes fold to single spaces so each field fits in one cell.
fn records(text: &str, delimiter: u8) -> impl Iterator<Item = Row<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut row = Vec::new();
        loop {
            let (field, end) = field(&mut rest, delimiter);
            row.push(field);
            if end == End::Record {
                return Some(row);
            }
        }
    })
}

fn field<'a>(rest: &mut &'a str, delimiter: u8) -> (Cow<'a, str>, End) {
    let text = *rest;
    let stop = |from: usize| {
        memchr3(
            delimiter,
            b'\n',
            b'\r',
            text.as_bytes().get(from..).unwrap_or_default(),
        )
        .map_or(text.len(), |offset| from + offset)
    };
    let (field, stop) = if let Some((mut field, after)) = quoted(text) {
        let stop = stop(after);
        if stop > after {
            field
                .to_mut()
                .push_str(text.get(after..stop).unwrap_or_default());
        }
        (one_line(field), stop)
    } else {
        let stop = stop(0);
        let field = text.get(..stop).unwrap_or_default().trim_ascii();
        (Cow::Borrowed(field), stop)
    };
    let (skip, end) = match text.as_bytes().get(stop) {
        None => (0, End::Record),
        Some(&byte) if byte == delimiter => (1, End::Field),
        Some(b'\r') if text.as_bytes().get(stop + 1) == Some(&b'\n') => (2, End::Record),
        Some(_) => (1, End::Record),
    };
    *rest = text.get(stop + skip..).unwrap_or_default();
    (field, end)
}

/// The unescaped content of a field that opens with a quote, and the offset after its closing
/// quote, or `None` when the quote never closes.
fn quoted(text: &str) -> Option<(Cow<'_, str>, usize)> {
    let body = text.strip_prefix('"')?;
    let mut close = 0;
    loop {
        close += memchr(b'"', body.as_bytes().get(close..)?)?;
        if body.as_bytes().get(close + 1) != Some(&b'"') {
            break;
        }
        close += 2;
    }
    let content = body.get(..close)?;
    let content = match content.contains("\"\"") {
        true => Cow::Owned(content.replace("\"\"", "\"")),
        false => Cow::Borrowed(content),
    };
    Some((content, close + 2))
}

fn one_line(field: Cow<'_, str>) -> Cow<'_, str> {
    match field {
        field if memchr3(b'\n', b'\r', b'\t', field.as_bytes()).is_some() => {
            Cow::Owned(field.split_whitespace().collect::<Vec<_>>().join(" "))
        }
        Cow::Borrowed(text) => Cow::Borrowed(text.trim_ascii()),
        Cow::Owned(text) => Cow::Owned(text.trim_ascii().to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delimiter(text: &str) -> u8 {
        best_fit(text).map_or(b',', |fit| fit.delimiter)
    }

    fn sniffed(bytes: &[u8]) -> Option<u8> {
        sniff(bytes).map(|format| {
            if format == Format::Tsv {
                b'\t'
            } else {
                delimiter(&String::from_utf8_lossy(bytes))
            }
        })
    }

    fn parse(text: &str, delimiter: u8) -> Vec<Vec<String>> {
        records(text, delimiter)
            .map(|row| row.iter().map(ToString::to_string).collect())
            .collect()
    }

    fn markdown(bytes: &[u8]) -> String {
        let document = extract(bytes, ParseOptions::default(), Format::Csv).unwrap();
        assert_eq!(document.total_pages, 1);
        document.pages[0].markdown.clone()
    }

    #[test]
    fn renders_a_header_and_rows() {
        assert_eq!(
            markdown(b"name,age\nAda,36\nGrace,45\n"),
            "| name | age |\n| --- | --- |\n| Ada | 36 |\n| Grace | 45 |"
        );
    }

    #[test]
    fn handles_quotes_embedded_newlines_and_pipes() {
        assert_eq!(
            markdown(b"k,v\n\"a, b\",\"line\none\r\ntwo\"\nx|y,\"say \"\"hi\"\"\"\n"),
            "| k | v |\n| --- | --- |\n| a, b | line one two |\n| x\\|y | say \"hi\" |"
        );
    }

    #[test]
    fn detects_delimiters_and_honors_the_tsv_hint() {
        let expected = "| a | b |\n| --- | --- |\n| 1,5 | 2 |";
        assert_eq!(markdown(b"a;b\n1,5;2\n"), expected);
        assert_eq!(markdown(b"a|b\n1,5|2\n"), expected);
        assert_eq!(markdown(b"a\tb\n1,5\t2\n"), expected);
        let tsv = extract(b"a,b\tc\n1\t2\n", ParseOptions::default(), Format::Tsv).unwrap();
        assert_eq!(
            tsv.pages[0].markdown,
            "| a,b | c |\n| --- | --- |\n| 1 | 2 |"
        );
    }

    #[test]
    fn strips_a_byte_order_mark() {
        assert_eq!(
            markdown(b"\xef\xbb\xbfa,b\n1,2\n"),
            "| a | b |\n| --- | --- |\n| 1 | 2 |"
        );
    }

    #[test]
    fn decodes_utf8_utf16_and_windows_1252() {
        let expected = "| name | city |\n| --- | --- |\n| José | Zürich |";
        assert_eq!(markdown("name,city\nJosé,Zürich\n".as_bytes()), expected);
        assert_eq!(markdown(b"name,city\nJos\xe9,Z\xfcrich\n"), expected);
        let utf16: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain(
                "name,city\nJosé,Zürich\n"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes),
            )
            .collect();
        assert_eq!(markdown(&utf16), expected);
        assert_eq!(
            markdown(b"a,b\n\x93q\x94,\x80\n"),
            "| a | b |\n| --- | --- |\n| “q” | € |"
        );
    }

    #[test]
    fn pads_ragged_rows_and_skips_blank_lines() {
        assert_eq!(
            markdown(b"\n\na,b,c\n\n1\n,,\n1,2,3,4\n"),
            "| a | b | c |  |\n| --- | --- | --- | --- |\n| 1 |  |  |  |\n| 1 | 2 | 3 | 4 |"
        );
    }

    #[test]
    fn splits_large_files_into_pages_that_repeat_the_header() {
        let mut csv = String::from("id,v\n");
        for row in 0..ROWS_PER_PAGE * 2 + 1 {
            csv.push_str(&format!("{row},x\n"));
        }
        let document = extract(csv.as_bytes(), ParseOptions::default(), Format::Csv).unwrap();
        assert_eq!(document.total_pages, 3);
        let rows: Vec<usize> = document
            .pages
            .iter()
            .map(|page| page.markdown.lines().count() - 2)
            .collect();
        assert_eq!(rows, [ROWS_PER_PAGE, ROWS_PER_PAGE, 1]);
        for page in &document.pages {
            assert!(page.markdown.starts_with("| id | v |\n| --- | --- |\n"));
        }
        assert!(document.pages[1].markdown.contains("| 1000 | x |"));
        assert!(document.pages[2].markdown.ends_with("| 2000 | x |"));
    }

    #[test]
    fn exactly_full_pages_do_not_leave_an_empty_page() {
        let mut csv = String::from("id,v\n");
        for row in 0..ROWS_PER_PAGE {
            csv.push_str(&format!("{row},x\n"));
        }
        let document = extract(csv.as_bytes(), ParseOptions::default(), Format::Csv).unwrap();
        assert_eq!(document.total_pages, 1);
    }

    #[test]
    fn selects_a_page_range() {
        let mut csv = String::from("id,v\n");
        for row in 0..ROWS_PER_PAGE * 2 + 1 {
            csv.push_str(&format!("{row},x\n"));
        }
        let options = |pages| ParseOptions {
            pages: Some(pages),
            ..ParseOptions::default()
        };
        let document = extract(csv.as_bytes(), options(2..=2), Format::Csv).unwrap();
        assert_eq!(document.total_pages, 3);
        assert_eq!(document.pages.len(), 1);
        assert_eq!(document.pages[0].number, 2);
        assert_eq!(
            extract(csv.as_bytes(), options(4..=4), Format::Csv),
            Err(ParseError::PageOutOfRange {
                page: 4,
                total_pages: 3
            })
        );
        assert_eq!(
            crate::parse(
                csv.as_bytes(),
                ParseOptions {
                    input_format: Some(Format::Csv),
                    ..options(0..=1)
                }
            ),
            Err(ParseError::InvalidPageRange)
        );
    }

    #[test]
    fn empty_input_has_no_pages() {
        let document = extract(b"\n \n", ParseOptions::default(), Format::Csv).unwrap();
        assert_eq!((document.total_pages, document.pages.len()), (0, 0));
    }

    #[test]
    fn a_header_alone_is_one_page() {
        assert_eq!(markdown(b"a,b\n"), "| a | b |\n| --- | --- |");
    }

    #[test]
    fn finds_each_supported_delimiter() {
        assert_eq!(delimiter("a,b,c\n1,2,3\n"), b',');
        assert_eq!(delimiter("a;b;c\n1,5;2,5;3\n"), b';');
        assert_eq!(delimiter("a\tb\tc\n1\t2\t3\n"), b'\t');
        assert_eq!(delimiter("a|b|c\n1|2|3\n"), b'|');
    }

    #[test]
    fn ignores_delimiters_inside_quotes() {
        assert_eq!(
            delimiter("name;note\nAda;\"a, b, c\"\nBob;\"d, e, f\"\n"),
            b';'
        );
    }

    #[test]
    fn defaults_to_comma_for_a_single_column() {
        assert_eq!(delimiter("alpha\nbeta\n"), b',');
    }

    #[test]
    fn sniffs_clearly_delimited_text() {
        assert_eq!(sniffed(b"id,name\n1,Ada\n2,Grace\n3,Edsger\n"), Some(b','));
        assert_eq!(sniffed(b"id\tname\n1\tAda\n2\tGrace\n"), Some(b'\t'));
    }

    #[test]
    fn does_not_sniff_prose_markup_or_binary() {
        assert_eq!(sniffed(b"Hello, world. This is prose, with commas.\nIt has two lines.\nAnd a third, here.\n"), None);
        assert_eq!(
            sniffed(b"<html><body>a,b,c\n1,2,3\n4,5,6\n</body></html>"),
            None
        );
        assert_eq!(
            sniffed(b"{\"a\":1,\"b\":2}\n{\"a\":3,\"b\":4}\n{\"a\":5,\"b\":6}\n"),
            None
        );
        assert_eq!(sniffed(b"a,b\0c\n1,2\0\n3,4\n"), None);
        assert_eq!(sniffed(b"a,b,c\n"), None);
        assert_eq!(sniffed(b""), None);
    }
    #[test]
    fn splits_records_on_every_line_ending() {
        assert_eq!(
            parse("a,b\r\nc,d\ne,f\rg,h", b','),
            [["a", "b"], ["c", "d"], ["e", "f"], ["g", "h"]]
        );
    }

    #[test]
    fn keeps_delimiters_and_newlines_inside_quotes() {
        assert_eq!(
            parse("\"a,b\",\"line\none\"\n\"say \"\"hi\"\"\",x\n", b','),
            [vec!["a,b", "line one"], vec!["say \"hi\"", "x"]]
        );
    }

    #[test]
    fn a_trailing_delimiter_ends_with_an_empty_field() {
        assert_eq!(parse("a,b,", b','), [["a", "b", ""]]);
        assert_eq!(parse("a,b\n", b','), [["a", "b"]]);
    }

    #[test]
    fn quotes_inside_a_field_are_text() {
        assert_eq!(parse("5\" pipe,x\n", b','), [["5\" pipe", "x"]]);
        assert_eq!(parse("\"a\"b,c\n", b','), [["ab", "c"]]);
    }

    #[test]
    fn an_unclosed_quote_does_not_swallow_the_file() {
        assert_eq!(
            parse("\"open,x\ny,z\n", b','),
            [["\"open", "x"], ["y", "z"]]
        );
    }
}
