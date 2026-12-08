use parser::{ExtractOptions, extract};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = extractDocument)]
pub fn extract_document(
    pdf: &[u8],
    start: Option<u32>,
    end: Option<u32>,
) -> Result<String, JsError> {
    let pages = match (start, end) {
        (None, None) => None,
        (Some(start), Some(end)) => Some(start as usize..=end as usize),
        _ => return Err(JsError::new("provide both start and end for a page range")),
    };
    let document = extract(
        pdf,
        ExtractOptions {
            pages,
            ..ExtractOptions::default()
        },
    )?;
    Ok(serde_json::to_string(&document)?)
}
