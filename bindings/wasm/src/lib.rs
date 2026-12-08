use serde::Deserialize;
use stophy_parser::{ExtractOptions, Format, extract};
use wasm_bindgen::prelude::*;

/// Converts a document with options written as the JSON of the TypeScript `ExtractOptions`,
/// and returns the document as JSON.
#[wasm_bindgen(js_name = extractDocument)]
pub fn extract_document(bytes: &[u8], options: &str) -> Result<String, JsError> {
    let options = serde_json::from_str::<Options>(options)?.into();
    let document = extract(bytes, options)?;
    Ok(serde_json::to_string(&document)?)
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    pages: Option<Pages>,
    format: Option<Format>,
    base_url: Option<String>,
    whole_page: bool,
    include: Vec<String>,
    exclude: Vec<String>,
    cleaned_html: bool,
    chunk_chars: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pages {
    start: usize,
    end: usize,
}

impl From<Options> for ExtractOptions {
    fn from(options: Options) -> Self {
        Self {
            pages: options.pages.map(|pages| pages.start..=pages.end),
            format: options.format,
            base_url: options.base_url,
            whole_page: options.whole_page,
            include: options.include,
            exclude: options.exclude,
            cleaned_html: options.cleaned_html,
            chunk_chars: options.chunk_chars,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_option_the_typescript_type_names() {
        let options: ExtractOptions = serde_json::from_str::<Options>(
            r#"{"pages":{"start":2,"end":4},"format":"mhtml","baseUrl":"https://a.example/","wholePage":true,"include":["article"],"exclude":["nav"],"cleanedHtml":true,"chunkChars":1500}"#,
        )
        .unwrap()
        .into();
        assert_eq!(
            options,
            ExtractOptions {
                pages: Some(2..=4),
                format: Some(Format::Mhtml),
                base_url: Some("https://a.example/".to_owned()),
                whole_page: true,
                include: vec!["article".to_owned()],
                exclude: vec!["nav".to_owned()],
                cleaned_html: true,
                chunk_chars: Some(1500),
            }
        );
        assert!(serde_json::from_str::<Options>(r#"{"page":1}"#).is_err());
    }

    #[test]
    fn every_typescript_format_name_reads_as_a_format() {
        let types = include_str!("types.ts");
        let union = types
            .split("export type Format =")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .unwrap();
        let names: Vec<&str> = union
            .split('|')
            .map(|name| name.trim().trim_matches('"'))
            .filter(|name| !name.is_empty())
            .collect();
        assert_eq!(names.len(), 23);
        for name in names {
            assert!(
                serde_json::from_str::<Format>(&format!("\"{name}\"")).is_ok(),
                "{name}"
            );
        }
    }
}
