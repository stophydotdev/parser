use parser::{Options, parse};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = parseDocument)]
pub fn parse_document(
    bytes: &[u8],
    start: Option<u32>,
    end: Option<u32>,
    base_url: Option<String>,
    main_content: bool,
    links: bool,
) -> Result<String, JsError> {
    let mut options = Options::new().main_content(main_content).links(links);
    match (start, end) {
        (None, None) => {}
        (Some(start), Some(end)) => options = options.pages(start as usize..=end as usize),
        _ => return Err(JsError::new("provide both start and end for a page range")),
    }
    if let Some(url) = base_url {
        options = options.base_url(url);
    }
    Ok(serde_json::to_string(&parse(bytes, &options)?)?)
}
