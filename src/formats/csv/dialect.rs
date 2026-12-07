use super::reader::Records;

const DELIMITERS: [u8; 4] = *b",;\t|";
const SAMPLE_BYTES: usize = 64 << 10;
const SAMPLE_RECORDS: usize = 100;
/// Records that sniffing needs before it calls text delimited.
const SNIFF_RECORDS: usize = 3;

struct Fit {
    delimiter: u8,
    records: usize,
    /// Records with the most common field count.
    consistent: usize,
    width: usize,
}

/// The delimiter that splits the start of the file into the most uniform rows.
pub(super) fn delimiter(text: &str) -> u8 {
    best_fit(text).map_or(b',', |fit| fit.delimiter)
}

/// The delimiter of text that is clearly a table: plain text, not markup, whose rows
/// agree on a field count of two or more.
pub(super) fn sniff(bytes: &[u8]) -> Option<u8> {
    let sample = &bytes[..bytes.len().min(SAMPLE_BYTES)];
    let body = sample.strip_prefix(b"\xef\xbb\xbf").unwrap_or(sample);
    let first = body.iter().find(|byte| !byte.is_ascii_whitespace())?;
    if matches!(first, b'<' | b'{' | b'[')
        || body
            .iter()
            .any(|&byte| byte < b' ' && !matches!(byte, b'\t' | b'\n' | b'\r'))
    {
        return None;
    }
    let fit = best_fit(&String::from_utf8_lossy(body))?;
    (fit.records >= SNIFF_RECORDS && fit.consistent * 10 >= fit.records * 9)
        .then_some(fit.delimiter)
}

fn best_fit(text: &str) -> Option<Fit> {
    let end = text.floor_char_boundary(SAMPLE_BYTES);
    let sample = &text[..end];
    let complete = end == text.len();
    let mut best: Option<Fit> = None;
    for delimiter in DELIMITERS {
        let fit = fit(sample, delimiter, complete);
        if fit.width >= 2
            && best
                .as_ref()
                .is_none_or(|best| (fit.consistent, fit.width) > (best.consistent, best.width))
        {
            best = Some(fit);
        }
    }
    best
}

fn fit(sample: &str, delimiter: u8, complete: bool) -> Fit {
    let mut records = Records::new(sample, delimiter);
    let mut fields = Vec::new();
    let mut widths = Vec::new();
    while widths.len() < SAMPLE_RECORDS && records.read(&mut fields) {
        if !(fields.len() == 1 && fields[0].trim_ascii().is_empty()) {
            widths.push(fields.len());
        }
    }
    if !complete {
        widths.pop();
    }
    let records = widths.len();
    widths.sort_unstable();
    let (mut consistent, mut width) = (0, 0);
    for run in widths.chunk_by(|a, b| a == b) {
        if run.len() >= consistent {
            (consistent, width) = (run.len(), run[0]);
        }
    }
    Fit {
        delimiter,
        records,
        consistent,
        width,
    }
}

#[cfg(test)]
mod tests {
    use super::{delimiter, sniff};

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
        assert_eq!(sniff(b"id,name\n1,Ada\n2,Grace\n3,Edsger\n"), Some(b','));
        assert_eq!(sniff(b"id\tname\n1\tAda\n2\tGrace\n"), Some(b'\t'));
    }

    #[test]
    fn does_not_sniff_prose_markup_or_binary() {
        assert_eq!(sniff(b"Hello, world. This is prose, with commas.\nIt has two lines.\nAnd a third, here.\n"), None);
        assert_eq!(
            sniff(b"<html><body>a,b,c\n1,2,3\n4,5,6\n</body></html>"),
            None
        );
        assert_eq!(
            sniff(b"{\"a\":1,\"b\":2}\n{\"a\":3,\"b\":4}\n{\"a\":5,\"b\":6}\n"),
            None
        );
        assert_eq!(sniff(b"a,b\0c\n1,2\0\n3,4\n"), None);
        assert_eq!(sniff(b"a,b,c\n"), None);
        assert_eq!(sniff(b""), None);
    }
}
