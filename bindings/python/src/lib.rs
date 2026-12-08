use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde::Deserialize;
use serde::de::IntoDeserializer;
use stophy_parser::{ExtractError, ExtractOptions, Format};

pyo3::import_exception!(stophy_parser, ParserError);

/// The compiled half of the `stophy_parser` package.
#[pymodule]
mod _native {
    #[pymodule_export]
    use super::extract;
}

/// Converts a document and returns it as the JSON the library serializes. The
/// `stophy_parser` package wraps it with typed arguments and results.
#[pyfunction]
#[pyo3(signature = (data, *, pages, format, base_url, whole_page, include, exclude, cleaned_html, chunk_chars))]
#[expect(
    clippy::too_many_arguments,
    reason = "one argument per keyword of the Python `extract`"
)]
fn extract(
    py: Python<'_>,
    data: &[u8],
    pages: Option<(i64, i64)>,
    format: Option<&str>,
    base_url: Option<String>,
    whole_page: bool,
    include: Vec<String>,
    exclude: Vec<String>,
    cleaned_html: bool,
    chunk_chars: Option<usize>,
) -> PyResult<String> {
    let format = format
        .map(|name| Format::deserialize(name.into_deserializer()))
        .transpose()
        .map_err(|error: serde::de::value::Error| PyValueError::new_err(error.to_string()))?;
    let options = ExtractOptions {
        pages: pages.map(|(start, end)| page_number(start)..=page_number(end)),
        format,
        base_url,
        whole_page,
        include,
        exclude,
        cleaned_html,
        chunk_chars,
    };
    py.detach(|| {
        let document =
            stophy_parser::extract(data, options).map_err(|error| parser_error(&error))?;
        serde_json::to_string(&document).map_err(|error| PyValueError::new_err(error.to_string()))
    })
}

/// A page number as the library reads it. A negative number becomes 0, which the library
/// rejects as an invalid page range.
fn page_number(number: i64) -> usize {
    usize::try_from(number).unwrap_or(0)
}

/// `stophy_parser.ParserError`, whose `kind` sorts the library's errors into the few a caller
/// acts on. Every unreadable document is `unreadable`, whatever its format.
fn parser_error(error: &ExtractError) -> PyErr {
    let kind = match error {
        ExtractError::InvalidPageRange => "invalid_page_range",
        ExtractError::PageOutOfRange { .. } => "page_out_of_range",
        ExtractError::PageFailed { .. } => "page_failed",
        ExtractError::Protected => "protected",
        ExtractError::TooLarge => "too_large",
        ExtractError::InvalidSelector { .. } => "invalid_selector",
        _ => "unreadable",
    };
    ParserError::new_err((kind, error.to_string()))
}
