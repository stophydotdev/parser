use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde::Deserialize;
use serde::de::IntoDeserializer;
use stophy_parser::{ParseError, ParseOptions};

mod python {
    pyo3::import_exception!(stophy_parser, ParseError);
}

/// The compiled half of the `stophy_parser` package.
#[pymodule]
mod _native {
    #[pymodule_export]
    use super::{page_count, parse};
}

/// Converts a document and returns it as the JSON the library serializes. The
/// `stophy_parser` package wraps it with typed arguments and results.
#[pyfunction]
#[pyo3(signature = (data, *, pages, input_format, content_type, base_url, formats, only_main_content, include_tags, exclude_tags, chunk_chars))]
#[expect(
    clippy::too_many_arguments,
    reason = "one argument per keyword of the Python `parse`"
)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "pyo3 extracts a Python list as an owned `Vec`, never a slice"
)]
fn parse(
    py: Python<'_>,
    data: &[u8],
    pages: Option<(i64, i64)>,
    input_format: Option<&str>,
    content_type: Option<String>,
    base_url: Option<String>,
    formats: Vec<String>,
    only_main_content: bool,
    include_tags: Vec<String>,
    exclude_tags: Vec<String>,
    chunk_chars: Option<usize>,
) -> PyResult<String> {
    let options = ParseOptions {
        pages: pages.map(|(start, end)| page_number(start)..=page_number(end)),
        input_format: input_format.map(named).transpose()?,
        content_type,
        base_url,
        formats: formats
            .iter()
            .map(|name| named(name))
            .collect::<PyResult<_>>()?,
        only_main_content,
        include_tags,
        exclude_tags,
        chunk_chars,
        ..ParseOptions::default()
    };
    py.detach(|| {
        let document = stophy_parser::parse(data, options).map_err(|error| parse_error(&error))?;
        serde_json::to_string(&document).map_err(|error| PyValueError::new_err(error.to_string()))
    })
}

/// Counts a document's pages as `parse` would report them, reading as little as the format
/// allows.
#[pyfunction]
#[pyo3(signature = (data, *, input_format))]
fn page_count(py: Python<'_>, data: &[u8], input_format: Option<&str>) -> PyResult<usize> {
    let input_format = input_format.map(named).transpose()?;
    py.detach(|| stophy_parser::page_count(data, input_format).map_err(|error| parse_error(&error)))
}

/// The library value with this name, such as the `Format` `"csv"` or the `OutputFormat`
/// `"rawHtml"`.
fn named<'de, T: Deserialize<'de>>(name: &'de str) -> PyResult<T> {
    T::deserialize(name.into_deserializer())
        .map_err(|error: serde::de::value::Error| PyValueError::new_err(error.to_string()))
}

/// A page number as the library reads it. A negative number becomes 0, which the library
/// rejects as an invalid page range.
fn page_number(number: i64) -> usize {
    usize::try_from(number).unwrap_or(0)
}

/// `stophy_parser.ParseError`, whose `kind` sorts the library's errors into the few a caller
/// acts on. Every unreadable document is `unreadable`, whatever its format.
fn parse_error(error: &ParseError) -> PyErr {
    let kind = match error {
        ParseError::InvalidPageRange => "invalid_page_range",
        ParseError::PageOutOfRange { .. } => "page_out_of_range",
        ParseError::PageFailed { .. } => "page_failed",
        ParseError::Protected => "protected",
        ParseError::LegacyOffice => "legacy_office",
        ParseError::TooLarge => "too_large",
        ParseError::InvalidSelector { .. } => "invalid_selector",
        _ => "unreadable",
    };
    python::ParseError::new_err((kind, error.to_string()))
}
