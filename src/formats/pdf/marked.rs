use std::collections::HashSet;

use memchr::memmem;
use pdf_oxide::PdfDocument;
use pdf_oxide::content::{Operator, parse_and_execute_text_only};
use pdf_oxide::object::Object;
use pdf_oxide::structure::McidScope;

const REPLACEMENT_TEXT: &str = "ActualText";

/// The marked pieces whose text the content itself replaces, which outranks the text a
/// structure element gives them.
pub(super) fn replaced(
    document: &PdfDocument,
    index: usize,
    scopes: &HashSet<McidScope>,
) -> HashSet<u32> {
    let mut found = HashSet::new();
    for scope in scopes {
        let (owner, content) = match scope {
            McidScope::Page(_) => (
                document.get_page(index).ok(),
                document.get_page_content_data(index).ok(),
            ),
            McidScope::Form(form) | McidScope::Pattern(form) => {
                let form = document.load_object(*form).ok();
                let content = form
                    .as_ref()
                    .and_then(|form| form.decode_stream_data().ok());
                (form, content)
            }
        };
        let resources = owner
            .as_ref()
            .and_then(|owner| owner.as_dict()?.get("Resources"))
            .and_then(|resources| document.resolve_object(resources).ok());
        let properties = resources
            .as_ref()
            .and_then(|resources| resources.as_dict()?.get("Properties"))
            .and_then(|properties| document.resolve_object(properties).ok());
        let content = content.unwrap_or_default();
        let named = properties.as_ref().is_some_and(|properties| {
            properties.as_dict().is_some_and(|properties| {
                properties.values().any(|value| {
                    document.resolve_object(value).is_ok_and(|value| {
                        value
                            .as_dict()
                            .is_some_and(|value| value.contains_key(REPLACEMENT_TEXT))
                    })
                })
            })
        });
        if named || memmem::find(&content, REPLACEMENT_TEXT.as_bytes()).is_some() {
            collect(document, &content, properties.as_ref(), &mut found);
        }
    }
    found
}

fn collect(
    document: &PdfDocument,
    content: &[u8],
    properties: Option<&Object>,
    found: &mut HashSet<u32>,
) {
    let mut open: Vec<Option<u32>> = Vec::new();
    let _ = parse_and_execute_text_only(content, |operator| {
        match operator {
            Operator::BeginMarkedContent { .. } => open.push(None),
            Operator::EndMarkedContent => {
                open.pop();
            }
            Operator::BeginMarkedContentDict {
                properties: value, ..
            } => {
                let value = match value.as_name() {
                    Some(name) => properties
                        .and_then(|properties| properties.as_dict()?.get(name))
                        .and_then(|value| document.resolve_object(value).ok()),
                    None => Some(*value),
                };
                let entries = value.as_ref().and_then(Object::as_dict);
                let own = entries
                    .and_then(|entries| entries.get("MCID")?.as_integer())
                    .and_then(|mcid| u32::try_from(mcid).ok());
                open.push(own);
                if entries.is_some_and(|entries| entries.contains_key(REPLACEMENT_TEXT)) {
                    found.extend(open.iter().rev().find_map(|mcid| *mcid));
                }
            }
            _ => {}
        }
        Ok(())
    });
}
