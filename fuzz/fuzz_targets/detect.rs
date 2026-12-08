#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = parser::Format::detect(data);
});
