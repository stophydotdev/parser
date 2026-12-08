#![no_main]

use parser::Format;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    parser_fuzz::check_package(data, &[Format::Odt, Format::Ods, Format::Odp]);
});
