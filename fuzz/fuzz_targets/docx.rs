#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| parser_fuzz::check_package(
    data,
    &[parser::Format::Docx]
));
