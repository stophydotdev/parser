use serde::Deserialize;
use stophy_parser::{
    AttributeQuery, Format, Images, OutputFormat, ParseOptions, page_count, parse,
};
use wasm_bindgen::prelude::*;

/// Converts a document with options written as the JSON of the TypeScript `ParseOptions`,
/// and returns the document as JSON.
#[wasm_bindgen(js_name = parseDocument)]
pub fn parse_document(bytes: &[u8], options: &str) -> Result<String, JsError> {
    let options = serde_json::from_str::<Options>(options)?.into();
    let document = parse(bytes, options)?;
    Ok(serde_json::to_string(&document)?)
}

/// Counts a document's pages as `parseDocument` would report them, with options written as the
/// JSON of the TypeScript `PageCountOptions`.
#[wasm_bindgen(js_name = countPages)]
pub fn count_pages(bytes: &[u8], options: &str) -> Result<usize, JsError> {
    let options = serde_json::from_str::<CountOptions>(options)?;
    Ok(page_count(bytes, options.input_format)?)
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct CountOptions {
    input_format: Option<Format>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    pages: Option<Pages>,
    input_format: Option<Format>,
    content_type: Option<String>,
    base_url: Option<String>,
    formats: Vec<OutputFormat>,
    only_main_content: Option<bool>,
    include_tags: Vec<String>,
    exclude_tags: Vec<String>,
    chunk_chars: Option<usize>,
    images: Images,
    max_output_bytes: Option<usize>,
    attributes: Vec<AttributeQuery>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pages {
    start: usize,
    end: usize,
}

impl From<Options> for ParseOptions {
    fn from(options: Options) -> Self {
        Self {
            pages: options.pages.map(|pages| pages.start..=pages.end),
            input_format: options.input_format,
            content_type: options.content_type,
            base_url: options.base_url,
            formats: options.formats,
            only_main_content: options.only_main_content.unwrap_or(true),
            include_tags: options.include_tags,
            exclude_tags: options.exclude_tags,
            chunk_chars: options.chunk_chars,
            images: options.images,
            max_output_bytes: options.max_output_bytes,
            attributes: options.attributes,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_option_the_typescript_type_names() {
        let options: ParseOptions = serde_json::from_str::<Options>(
            r#"{"pages":{"start":2,"end":4},"inputFormat":"mhtml","contentType":"text/html; charset=koi8-r","baseUrl":"https://a.example/","formats":["markdown","html","rawHtml","links","images"],"onlyMainContent":false,"includeTags":["article"],"excludeTags":["nav"],"chunkChars":1500,"images":"omit","maxOutputBytes":4096,"attributes":[{"selector":"a.pdf","attribute":"href"}]}"#,
        )
        .unwrap()
        .into();
        assert_eq!(
            options,
            ParseOptions {
                pages: Some(2..=4),
                input_format: Some(Format::Mhtml),
                content_type: Some("text/html; charset=koi8-r".to_owned()),
                base_url: Some("https://a.example/".to_owned()),
                formats: vec![
                    OutputFormat::Markdown,
                    OutputFormat::Html,
                    OutputFormat::RawHtml,
                    OutputFormat::Links,
                    OutputFormat::Images,
                ],
                only_main_content: false,
                include_tags: vec!["article".to_owned()],
                exclude_tags: vec!["nav".to_owned()],
                chunk_chars: Some(1500),
                images: Images::Omit,
                max_output_bytes: Some(4096),
                attributes: vec![AttributeQuery {
                    selector: "a.pdf".to_owned(),
                    attribute: "href".to_owned(),
                }],
                ..ParseOptions::default()
            }
        );
        assert!(serde_json::from_str::<Options>(r#"{"page":1}"#).is_err());
        let defaults: ParseOptions = serde_json::from_str::<Options>("{}").unwrap().into();
        assert_eq!(defaults, ParseOptions::default());
    }

    #[test]
    fn counts_pages_with_the_format_the_options_name() {
        assert_eq!(
            count_pages(b"a\n1\n", r#"{"inputFormat":"csv"}"#).ok(),
            Some(1)
        );
        assert_eq!(count_pages(b"<p>Hi there.</p>", "{}").ok(), Some(1));
        assert!(serde_json::from_str::<CountOptions>(r#"{"pages":1}"#).is_err());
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
