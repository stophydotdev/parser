use serde_json::Value;

use crate::model::Block;
use crate::{ExtractError, render};

/// Whether JSON text is a Jupyter notebook.
pub(super) fn detect(bytes: &[u8]) -> bool {
    memchr::memmem::find(bytes, b"\"nbformat\"").is_some()
        && memchr::memmem::find(bytes, b"\"cells\"").is_some()
}

/// Markdown cells as written; code and raw cells, and the text their runs printed, as code.
pub(super) fn markdown(bytes: &[u8]) -> Result<String, ExtractError> {
    let notebook: Value =
        serde_json::from_slice(bytes).map_err(|_| ExtractError::InvalidNotebook)?;
    let cells = notebook["cells"]
        .as_array()
        .ok_or(ExtractError::InvalidNotebook)?;
    let language = notebook["metadata"]["language_info"]["name"]
        .as_str()
        .or_else(|| notebook["metadata"]["kernelspec"]["language"].as_str())
        .map(str::to_owned);
    let code = |language: Option<String>, text: String| {
        render::markdown(&[Block::Code { language, text }])
    };
    let mut parts = Vec::new();
    for cell in cells {
        let source = text(&cell["source"]);
        match cell["cell_type"].as_str() {
            Some("markdown") => parts.push(source.trim().to_owned()),
            Some("code") => {
                parts.push(code(language.clone(), source));
                for output in cell["outputs"].as_array().into_iter().flatten() {
                    let data = &output["data"];
                    if let Some(markdown) = data.get("text/markdown") {
                        parts.push(text(markdown).trim().to_owned());
                    } else {
                        let printed = text(data.get("text/plain").unwrap_or(&output["text"]));
                        if !printed.is_empty() {
                            parts.push(code(None, printed));
                        }
                    }
                }
            }
            _ => parts.push(code(None, source)),
        }
    }
    parts.retain(|part| !part.is_empty());
    Ok(parts.join("\n\n"))
}

/// Notebook text is a string or a list of lines.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim_end().to_owned(),
        Value::Array(lines) => lines
            .iter()
            .filter_map(Value::as_str)
            .collect::<String>()
            .trim_end()
            .to_owned(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cells_and_text_outputs() {
        let notebook = br##"{"nbformat": 4, "metadata": {"language_info": {"name": "python"}}, "cells": [
            {"cell_type": "markdown", "source": ["# Title\n", "Some *text*."]},
            {"cell_type": "code", "source": "print(1)", "outputs": [
                {"output_type": "stream", "text": ["1\n"]},
                {"output_type": "display_data", "data": {"image/png": "AAAA"}},
                {"output_type": "execute_result", "data": {"text/markdown": "**done**", "text/plain": "done"}}]}]}"##;
        assert!(detect(notebook));
        assert_eq!(
            markdown(notebook).unwrap(),
            "# Title\nSome *text*.\n\n```python\nprint(1)\n```\n\n```\n1\n```\n\n**done**"
        );
        assert_eq!(
            markdown(b"{\"nbformat\": 4}"),
            Err(ExtractError::InvalidNotebook)
        );
    }
}
