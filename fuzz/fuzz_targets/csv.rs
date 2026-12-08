#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| parser_fuzz::check(
    data,
    &[parser::Format::Csv, parser::Format::Tsv]
));
