#![no_main]

use stophy_parser::{Format, ParseOptions, decode, page_count, parse};

const CODINGS: [Option<&str>; 5] = [None, Some("gzip"), Some("deflate"), Some("br"), Some("zstd")];

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = Format::detect(data);
    let _ = page_count(data, None);
    let options = ParseOptions {
        max_output_bytes: Some(64 << 20),
        ..ParseOptions::default()
    };
    let _ = parse(data, options);
    let coding = CODINGS[usize::from(data.first().copied().unwrap_or(0)) % CODINGS.len()];
    let _ = decode(data, Some("text/html"), coding, 1 << 20);
});
