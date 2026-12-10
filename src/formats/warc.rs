use super::archive::{Gathered, MAX_FILES};
use super::mime::{self, Fields};
use crate::{Document, ParseError, ParseOptions, decode};

/// Recognizes a WARC file by the version line that opens its first record.
pub(super) fn detect(bytes: &[u8]) -> bool {
    bytes.starts_with(b"WARC/")
}

/// Converts each successful HTTP response in a web archive, in archive order. A response's
/// first page opens with its address as a heading, and its links resolve against that address.
/// Requests, metadata, redirects and errors are left out, and so are the stylesheets, scripts
/// and images a page loads, which the response's `Content-Type` names.
pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let mut gathered = Gathered::default();
    let mut responses = 0;
    let mut records = Records(bytes).peekable();
    if records.peek().is_none() {
        return Err(ParseError::InvalidWarc);
    }
    for record in records {
        crate::stop::check(options.stop.as_ref())?;
        if !record
            .fields
            .get("warc-type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("response"))
        {
            continue;
        }
        responses += 1;
        if responses > MAX_FILES {
            gathered.truncated = true;
            break;
        }
        crate::stop::check(options.stop.as_ref())?;
        let Ok(body) = decode::body(record.block) else {
            continue;
        };
        if !body
            .status
            .is_some_and(|status| (200..300).contains(&status))
            || body.content_type.is_some_and(loaded_by_page)
        {
            continue;
        }
        let address = record
            .fields
            .get("warc-target-uri")
            .unwrap_or_default()
            .trim_start_matches('<')
            .trim_end_matches('>');
        let page_options = ParseOptions {
            base_url: Some(address.to_owned()),
            formats: options.formats.clone(),
            only_main_content: options.only_main_content,
            include_tags: options.include_tags.clone(),
            exclude_tags: options.exclude_tags.clone(),
            stop: options.stop.clone(),
            ..ParseOptions::default()
        };
        gathered.add(address, &body, page_options)?;
    }
    gathered.finish(options.pages)
}

/// A stylesheet, script or image, which a page loads rather than a reader reads.
fn loaded_by_page(content_type: &str) -> bool {
    let media = mime::media_type(content_type).to_ascii_lowercase();
    media == "text/css"
        || media.contains("javascript")
        || media.contains("ecmascript")
        || media.starts_with("image/")
}

struct Record<'a> {
    fields: Fields,
    block: &'a [u8],
}

/// The complete records of a WARC file, up to the first that is malformed or cut short.
struct Records<'a>(&'a [u8]);

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        let rest = self.0.trim_ascii_start();
        if !detect(rest) {
            return None;
        }
        let (fields, after) = Fields::split(rest)?;
        let length = fields.get("content-length")?.parse().ok()?;
        let block = after.get(..length)?;
        self.0 = &after[length..];
        Some(Record { fields, block })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: &str, uri: &str, block: &str) -> String {
        format!(
            "WARC/1.0\r\nWARC-Type: {kind}\r\nWARC-Target-URI: <{uri}>\r\nContent-Length: {}\r\n\r\n{block}\r\n\r\n",
            block.len()
        )
    }

    #[test]
    fn reads_records_until_one_is_cut_short() {
        let mut warc = record("warcinfo", "", "software: test");
        warc += &record(
            "response",
            "https://a.example/",
            "HTTP/1.1 200 OK\r\n\r\nhi",
        );
        warc += "WARC/1.0\r\nContent-Length: 99\r\n\r\nshort";
        let kinds: Vec<String> = Records(warc.as_bytes())
            .map(|record| record.fields.get("warc-type").unwrap().to_owned())
            .collect();
        assert_eq!(kinds, ["warcinfo", "response"]);
    }

    #[test]
    fn leaves_out_what_a_page_loads() {
        assert!(loaded_by_page("text/css; charset=utf-8"));
        assert!(loaded_by_page("application/x-javascript"));
        assert!(loaded_by_page("image/svg+xml"));
        assert!(!loaded_by_page("text/html"));
        assert!(!loaded_by_page("application/pdf"));
    }
}
