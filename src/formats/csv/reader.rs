use std::borrow::Cow;

use memchr::{memchr, memchr3};

/// Splits delimited text into records of fields without copying unless a field
/// needs unescaping. Fields come back trimmed, with line breaks and tabs inside
/// quotes folded to single spaces, so that each fits in one table cell. A quote
/// opens a quoted field only at the start of a field, and a quote that never closes
/// is ordinary text.
pub(super) struct Records<'a> {
    rest: &'a str,
    delimiter: u8,
}

enum End {
    Delimiter,
    Record,
}

impl<'a> Records<'a> {
    pub(super) fn new(text: &'a str, delimiter: u8) -> Self {
        Self {
            rest: text,
            delimiter,
        }
    }

    /// Replaces `fields` with the next record's fields. Returns false at the end.
    pub(super) fn read(&mut self, fields: &mut Vec<Cow<'a, str>>) -> bool {
        fields.clear();
        if self.rest.is_empty() {
            return false;
        }
        loop {
            let (field, end) = self.field();
            fields.push(field);
            if matches!(end, End::Record) {
                return true;
            }
        }
    }

    fn field(&mut self) -> (Cow<'a, str>, End) {
        if self.rest.as_bytes().first() == Some(&b'"')
            && let Some(quoted) = self.quoted()
        {
            return quoted;
        }
        let rest = self.rest;
        let stop = self.stop(0);
        (Cow::Borrowed(rest[..stop].trim_ascii()), self.advance(stop))
    }

    fn quoted(&mut self) -> Option<(Cow<'a, str>, End)> {
        let rest = self.rest;
        let mut unescaped: Option<String> = None;
        let mut start = 1;
        let close = loop {
            let close = start + memchr(b'"', &rest.as_bytes()[start..])?;
            if rest.as_bytes().get(close + 1) != Some(&b'"') {
                break close;
            }
            unescaped
                .get_or_insert_with(String::new)
                .push_str(&rest[start..=close]);
            start = close + 2;
        };
        let stop = self.stop(close + 1);
        let trailing = &rest[close + 1..stop];
        let field = match unescaped {
            None if trailing.is_empty() => Cow::Borrowed(&rest[start..close]),
            unescaped => {
                let mut field = unescaped.unwrap_or_default();
                field.push_str(&rest[start..close]);
                field.push_str(trailing);
                Cow::Owned(field)
            }
        };
        Some((single_line(field), self.advance(stop)))
    }

    fn stop(&self, from: usize) -> usize {
        memchr3(self.delimiter, b'\n', b'\r', &self.rest.as_bytes()[from..])
            .map_or(self.rest.len(), |offset| from + offset)
    }

    fn advance(&mut self, stop: usize) -> End {
        let rest = self.rest;
        let (skip, end) = match rest.as_bytes().get(stop) {
            None => (0, End::Record),
            Some(&byte) if byte == self.delimiter => (1, End::Delimiter),
            Some(b'\r') if rest.as_bytes().get(stop + 1) == Some(&b'\n') => (2, End::Record),
            Some(_) => (1, End::Record),
        };
        self.rest = &rest[(stop + skip).min(rest.len())..];
        end
    }
}

fn single_line(field: Cow<'_, str>) -> Cow<'_, str> {
    if memchr3(b'\n', b'\r', b'\t', field.as_bytes()).is_some() {
        return Cow::Owned(field.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    match field {
        Cow::Borrowed(text) => Cow::Borrowed(text.trim_ascii()),
        Cow::Owned(text) => Cow::Owned(text.trim_ascii().to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::Records;

    fn parse(text: &str, delimiter: u8) -> Vec<Vec<String>> {
        let mut records = Records::new(text, delimiter);
        let mut fields = Vec::new();
        let mut parsed = Vec::new();
        while records.read(&mut fields) {
            parsed.push(fields.iter().map(ToString::to_string).collect());
        }
        parsed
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
