use super::text;
use crate::model::Block;

/// Whether the text is one or more JSON values: it opens with `{` or `[`, and its brackets and
/// strings close in order.
pub(super) fn detect(bytes: &[u8]) -> bool {
    let text = text::lines(bytes);
    text.trim_start().starts_with(['{', '[']) && layout(&text, false).is_some()
}

/// The JSON in a code block. Text already on several lines stays as written; a value on one
/// line is laid out with one member per line, changing only whitespace, unless the layout
/// would outgrow [`LAYOUT_GROWTH`] times the text, as deep nesting does, when it stays as written.
pub(super) fn blocks(bytes: &[u8]) -> Vec<Block> {
    let text = text::lines(bytes);
    let text = text.trim();
    let text = if text.contains('\n') {
        text.to_owned()
    } else {
        layout(text, true).unwrap_or_else(|| text.to_owned())
    };
    vec![Block::Code {
        language: Some("json".to_owned()),
        text,
    }]
}

/// How many times its text a laid-out value may grow. Indentation grows with the square of the
/// nesting depth, so a small, deeply nested document would otherwise exhaust memory.
const LAYOUT_GROWTH: usize = 16;

/// Checks the bracket and string structure, and with `indent` lays the value out. Returns
/// `None` when a bracket or string does not close in order, or when the layout would outgrow
/// [`LAYOUT_GROWTH`] times the text.
fn layout(text: &str, indent: bool) -> Option<String> {
    let budget = text.len().saturating_mul(LAYOUT_GROWTH);
    let mut out = String::with_capacity(if indent { text.len() * 2 } else { 0 });
    let mut stack = Vec::new();
    let mut chars = text.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    while let Some(ch) = chars.next() {
        if out.len() > budget {
            return None;
        }
        match ch {
            '"' => {
                out.push('"');
                loop {
                    let ch = chars.next()?;
                    if indent {
                        out.push(ch);
                    }
                    match ch {
                        '\\' => {
                            let escaped = chars.next()?;
                            if indent {
                                out.push(escaped);
                            }
                        }
                        '"' => break,
                        _ => {}
                    }
                }
                if !indent {
                    out.clear();
                }
            }
            '{' | '[' => {
                stack.push(if ch == '{' { '}' } else { ']' });
                if indent {
                    out.push(ch);
                    while chars.next_if(|next| next.is_whitespace()).is_some() {}
                    if chars.peek().is_some_and(|next| matches!(next, '}' | ']')) {
                        continue;
                    }
                    newline(&mut out, stack.len());
                }
            }
            '}' | ']' => {
                if stack.pop()? != ch {
                    return None;
                }
                if indent {
                    if !out.ends_with(['{', '[']) {
                        newline(&mut out, stack.len());
                    }
                    out.push(ch);
                }
            }
            ',' if indent => {
                out.push(',');
                newline(&mut out, stack.len());
            }
            ':' if indent => out.push_str(": "),
            _ if ch.is_whitespace() => {
                if indent && stack.is_empty() && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            _ if !(ch.is_ascii_digit() || "-+.eEtrufalsn,:".contains(ch)) => return None,
            _ if indent => out.push(ch),
            _ => {}
        }
    }
    stack.is_empty().then(|| out.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    #[test]
    fn detects_json_values_and_json_lines() {
        assert!(detect(br#"{"a": [1, {"b": "}"}]}"#));
        assert!(detect(b"{\"a\":1}\n{\"a\":2}\n"));
        assert!(!detect(br#"{"a": [1}"#));
        assert!(!detect(br#"{"a": "open}"#));
        assert!(!detect(b"[link](x)"));
    }

    #[test]
    fn deeply_nested_one_line_json_stays_as_written() {
        let deep = format!("{}1{}", "[".repeat(20_000), "]".repeat(20_000));
        assert_eq!(
            render::markdown(&blocks(deep.as_bytes())).unwrap(),
            format!("```json\n{deep}\n```")
        );
    }

    #[test]
    fn lays_out_one_line_json_and_keeps_formatted_json() {
        assert_eq!(
            render::markdown(&blocks(br#"{"a":[1,2],"b":{},"c":"x, y: \"z\""}"#)).unwrap(),
            "```json\n{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {},\n  \"c\": \"x, y: \\\"z\\\"\"\n}\n```"
        );
        assert_eq!(
            render::markdown(&blocks(b"{\n    \"kept\": true\n}\n")).unwrap(),
            "```json\n{\n    \"kept\": true\n}\n```"
        );
    }
}
