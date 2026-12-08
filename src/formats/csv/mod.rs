mod dialect;
mod reader;

use std::borrow::Cow;
use std::ops::Deref;

use reader::Records;

use super::{Format, text};
use crate::{ExtractError, ExtractOptions, ExtractedDocument, ExtractedPage, render};

/// Data rows on each page. Every page repeats the header row.
const ROWS_PER_PAGE: usize = 1_000;
/// Bytes that repeating the header row may add across pages, beyond the input's own size.
const MAX_HEADER_REPEATS: usize = 64 << 20;

/// Identifies delimited text that is clearly a table.
pub(super) fn sniff(bytes: &[u8]) -> Option<Format> {
    dialect::sniff(bytes).map(|delimiter| {
        if delimiter == b'\t' {
            Format::Tsv
        } else {
            Format::Csv
        }
    })
}

/// Converts delimited text to Markdown tables of up to [`ROWS_PER_PAGE`] data rows,
/// one per page. The first nonblank row is the header.
pub(super) fn extract(
    bytes: &[u8],
    options: ExtractOptions,
    format: Format,
) -> Result<ExtractedDocument, ExtractError> {
    let pages = options.pages;
    if pages
        .as_ref()
        .is_some_and(|range| *range.start() == 0 || range.is_empty())
    {
        return Err(ExtractError::InvalidPageRange);
    }
    let bytes = text::without_bom(bytes);
    let text = text::decode(&bytes);
    let delimiter = if format == Format::Tsv {
        b'\t'
    } else {
        dialect::delimiter(&text)
    };
    let wanted = |number: usize| pages.as_ref().is_none_or(|range| range.contains(&number));

    let mut records = Records::new(&text, delimiter);
    let mut fields = Vec::new();
    let mut header: Vec<Cow<str>> = Vec::new();
    let mut rows = Rows::default();
    let mut repeats = bytes.len().saturating_add(MAX_HEADER_REPEATS);
    let mut taken = Vec::new();
    let (mut number, mut in_page) = (1, 0);
    while records.read(&mut fields) {
        if fields.iter().all(|field| field.is_empty()) {
            continue;
        }
        if header.is_empty() {
            header.append(&mut fields);
            continue;
        }
        if in_page == ROWS_PER_PAGE {
            if wanted(number) {
                taken.push(rows.page(number, &header, &mut repeats)?);
            }
            (number, in_page) = (number + 1, 0);
        }
        in_page += 1;
        if wanted(number) {
            rows.push(&mut fields);
        }
    }
    let total_pages = if header.is_empty() {
        0
    } else {
        if wanted(number) {
            taken.push(rows.page(number, &header, &mut repeats)?);
        }
        number
    };
    if let Some(range) = &pages
        && *range.end() > total_pages
    {
        return Err(ExtractError::PageOutOfRange {
            page: *range.end(),
            total_pages,
        });
    }
    Ok(ExtractedDocument {
        total_pages,
        pages: taken,
    })
}

/// The data rows of one page, stored back to back so that a page costs no
/// allocation per row or cell.
#[derive(Default)]
struct Rows<'a> {
    cells: Vec<Cow<'a, str>>,
    lengths: Vec<usize>,
}

impl<'a> Rows<'a> {
    fn push(&mut self, row: &mut Vec<Cow<'a, str>>) {
        self.lengths.push(row.len());
        self.cells.append(row);
    }

    /// Renders the header and the stored rows as a table, and empties the rows. The
    /// header row and its delimiter row are charged against `repeats`.
    fn page(
        &mut self,
        number: usize,
        header: &[Cow<'_, str>],
        repeats: &mut usize,
    ) -> Result<ExtractedPage, ExtractError> {
        let columns = self.lengths.iter().copied().fold(header.len(), usize::max);
        let header_text: usize = header.iter().map(|cell| cell.len()).sum();
        *repeats = repeats
            .checked_sub(header_text + 9 * columns)
            .ok_or(ExtractError::TooLarge)?;
        let text: usize = self.cells.iter().chain(header).map(|cell| cell.len()).sum();
        let cells = self.cells.len() + header.len();
        let mut markdown =
            String::with_capacity(text + 3 * cells + 2 * self.lengths.len() + 6 * columns + 8);
        let mut rest = self.cells.as_slice();
        let body = self.lengths.iter().map(|&length| {
            let (row, tail) = rest.split_at(length);
            rest = tail;
            row.iter().map(Deref::deref)
        });
        render::table(
            &mut markdown,
            std::iter::once(header.iter().map(Deref::deref)).chain(body),
            columns,
        );
        self.cells.clear();
        self.lengths.clear();
        Ok(ExtractedPage { number, markdown })
    }
}

#[cfg(test)]
mod tests {
    use super::{ROWS_PER_PAGE, extract};
    use crate::{ExtractError, ExtractOptions, Format};

    fn markdown(bytes: &[u8]) -> String {
        let document = extract(bytes, ExtractOptions::default(), Format::Csv).unwrap();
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
        let tsv = extract(b"a,b\tc\n1\t2\n", ExtractOptions::default(), Format::Tsv).unwrap();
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
    fn pads_the_header_of_ragged_rows_and_skips_blank_lines() {
        assert_eq!(
            markdown(b"\n\na,b,c\n\n1\n,,\n1,2,3,4\n"),
            "| a | b | c |  |\n| --- | --- | --- | --- |\n| 1 |\n| 1 | 2 | 3 | 4 |"
        );
    }

    #[test]
    fn splits_large_files_into_pages_that_repeat_the_header() {
        let mut csv = String::from("id,v\n");
        for row in 0..ROWS_PER_PAGE * 2 + 1 {
            csv.push_str(&format!("{row},x\n"));
        }
        let document = extract(csv.as_bytes(), ExtractOptions::default(), Format::Csv).unwrap();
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
        let document = extract(csv.as_bytes(), ExtractOptions::default(), Format::Csv).unwrap();
        assert_eq!(document.total_pages, 1);
    }

    #[test]
    fn selects_a_page_range() {
        let mut csv = String::from("id,v\n");
        for row in 0..ROWS_PER_PAGE * 2 + 1 {
            csv.push_str(&format!("{row},x\n"));
        }
        let options = |pages| ExtractOptions {
            pages: Some(pages),
            ..ExtractOptions::default()
        };
        let document = extract(csv.as_bytes(), options(2..=2), Format::Csv).unwrap();
        assert_eq!(document.total_pages, 3);
        assert_eq!(document.pages.len(), 1);
        assert_eq!(document.pages[0].number, 2);
        assert_eq!(
            extract(csv.as_bytes(), options(4..=4), Format::Csv),
            Err(ExtractError::PageOutOfRange {
                page: 4,
                total_pages: 3
            })
        );
        assert_eq!(
            extract(csv.as_bytes(), options(0..=1), Format::Csv),
            Err(ExtractError::InvalidPageRange)
        );
    }

    #[test]
    fn empty_input_has_no_pages() {
        let document = extract(b"\n \n", ExtractOptions::default(), Format::Csv).unwrap();
        assert_eq!((document.total_pages, document.pages.len()), (0, 0));
    }

    #[test]
    fn a_header_alone_is_one_page() {
        assert_eq!(markdown(b"a,b\n"), "| a | b |\n| --- | --- |");
    }
}
