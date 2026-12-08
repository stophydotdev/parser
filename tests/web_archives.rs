use std::io::Write;

use stophy_parser::{ExtractError, ExtractOptions, Format, extract};

const PAGE: &str = "<!doctype html><html><head><title>Guide</title></head><body><main><article>\
<h1>Getting started</h1><p>Install the tool, then read the <a href=\"reference\">reference</a> \
for every option it takes and the defaults it uses.</p></article></main></body></html>";

fn record(kind: &str, uri: &str, block: &str) -> String {
    format!(
        "WARC/1.1\r\nWARC-Type: {kind}\r\nWARC-Target-URI: <{uri}>\r\nContent-Type: application/http; msgtype={kind}\r\nContent-Length: {}\r\n\r\n{block}\r\n\r\n",
        block.len()
    )
}

fn response(status: &str, content_type: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n\r\n{body}")
}

fn crawl() -> Vec<String> {
    vec![
        record("warcinfo", "", "software: test\r\n"),
        record(
            "request",
            "https://docs.example/guide/",
            "GET /guide/ HTTP/1.1\r\n\r\n",
        ),
        record(
            "response",
            "https://docs.example/guide/",
            &response("200 OK", "text/html; charset=utf-8", PAGE),
        ),
        record(
            "response",
            "https://docs.example/old",
            &response("301 Moved Permanently", "text/html", "<p>Moved</p>"),
        ),
        record(
            "response",
            "https://docs.example/site.css",
            &response("200 OK", "text/css", "body { color: red }"),
        ),
        record(
            "response",
            "https://docs.example/robots.txt",
            &response("200 OK", "text/plain", "User-agent: *\nDisallow: /private"),
        ),
    ]
}

fn markdown(bytes: &[u8]) -> Vec<String> {
    let document = extract(bytes, ExtractOptions::default()).expect("archive should convert");
    document
        .pages
        .into_iter()
        .map(|page| page.markdown)
        .collect()
}

#[test]
fn web_archives_convert_each_successful_response_under_its_address() {
    let warc = crawl().concat();
    assert_eq!(Format::detect(warc.as_bytes()), Some(Format::Warc));
    let expected = [
        "# https://docs.example/guide/\n\n# Getting started\n\nInstall the tool, then read the [reference](https://docs.example/guide/reference) for every option it takes and the defaults it uses.",
        "# https://docs.example/robots.txt\n\nUser-agent: *\nDisallow: /private",
    ];
    assert_eq!(markdown(warc.as_bytes()), expected);

    let gzipped: Vec<u8> = crawl()
        .iter()
        .flat_map(|record| {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(record.as_bytes()).unwrap();
            encoder.finish().unwrap()
        })
        .collect();
    assert_eq!(markdown(&gzipped), expected);
}

#[test]
fn a_truncated_web_archive_keeps_its_complete_records() {
    let warc = crawl().concat();
    let cut = warc.find("https://docs.example/robots.txt").unwrap();
    assert_eq!(markdown(&warc.as_bytes()[..cut]).len(), 1);
    assert_eq!(
        extract(
            b"WARC/1.0\r\nWARC-Type: response\r\n",
            ExtractOptions::default()
        )
        .err(),
        Some(ExtractError::InvalidWarc)
    );
}

#[test]
fn saved_pages_convert_their_html_part_against_the_saved_address() {
    let mhtml = "From: <Saved by Blink>\r\nSnapshot-Content-Location: https://docs.example/guide/\r\nSubject: Guide\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\ttype=\"text/html\";\r\n\tboundary=\"----MultipartBoundary--abc----\"\r\n\r\n\r\n------MultipartBoundary--abc----\r\nContent-Type: text/html\r\nContent-ID: <frame-1@mhtml.blink>\r\nContent-Transfer-Encoding: quoted-printable\r\nContent-Location: https://docs.example/guide/\r\n\r\n<!DOCTYPE html><html><head><meta http-equiv=3D\"Content-Type\" content=3D\"t=\r\next/html; charset=3DUTF-8\"><title>Guide</title></head><body><main><article>=\r\n<h1>Caf=C3=A9 guide</h1><p>Install the tool, then read the <a href=3D\"referen=\r\nce\">reference</a> for every option it takes and the defaults it uses.</p></a=\r\nrticle></main></body></html>\r\n------MultipartBoundary--abc----\r\nContent-Type: image/png\r\nContent-Transfer-Encoding: base64\r\nContent-Location: https://docs.example/logo.png\r\n\r\niVBORw0KGgo=\r\n------MultipartBoundary--abc------\r\n";
    assert_eq!(Format::detect(mhtml.as_bytes()), Some(Format::Mhtml));
    let document = extract(mhtml.as_bytes(), ExtractOptions::default()).unwrap();
    assert_eq!(document.metadata.title.as_deref(), Some("Guide"));
    assert_eq!(
        document.pages[0].markdown,
        "# Caf\u{e9} guide\n\nInstall the tool, then read the [reference](https://docs.example/guide/reference) for every option it takes and the defaults it uses."
    );
}
