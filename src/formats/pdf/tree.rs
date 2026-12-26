use std::collections::{HashMap, HashSet};

use pdf_oxide::PdfDocument;
use pdf_oxide::object::{Object, ObjectRef};

/// Loads every object of a file whose page tree is damaged.
///
/// pdf_oxide only looks for lost objects once a page is missing, and by then has given that
/// page's number to another one. The page asked for here cannot exist, so none is numbered
/// until the search is over.
pub(super) fn recover(document: &PdfDocument) {
    let _ = document.get_page(usize::MAX);
}

/// Whether the page tree says how many pages there are.
pub(super) fn has_count(document: &PdfDocument) -> bool {
    root(document).is_some_and(|root| count(document, root).is_some())
}

/// Whether the page tree leads to as many pages as it says there are.
pub(super) fn is_whole(document: &PdfDocument) -> bool {
    root(document).is_some_and(|root| {
        count(document, root).is_some_and(|count| pages(document, root) == Some(count))
    })
}

fn root(document: &PdfDocument) -> Option<ObjectRef> {
    document
        .catalog()
        .ok()?
        .as_dict()?
        .get("Pages")?
        .as_reference()
}

fn node(document: &PdfDocument, node: ObjectRef) -> Option<HashMap<String, Object>> {
    match document.load_object(node).ok()? {
        Object::Dictionary(node) => Some(node),
        _ => None,
    }
}

fn count(document: &PdfDocument, root: ObjectRef) -> Option<usize> {
    let count = node(document, root)?.get("Count")?.as_integer()?;
    usize::try_from(count).ok()
}

/// The pages under a node, or nothing when part of the tree is unreadable or repeats.
fn pages(document: &PdfDocument, root: ObjectRef) -> Option<usize> {
    let mut left = vec![root];
    let mut seen = HashSet::new();
    let mut pages = 0;
    while let Some(next) = left.pop() {
        if !seen.insert(next) {
            return None;
        }
        let node = node(document, next)?;
        match node.get("Type")?.as_name()? {
            "Page" => pages += 1,
            "Pages" => {
                for kid in node.get("Kids")?.as_array()? {
                    left.push(kid.as_reference()?);
                }
            }
            _ => return None,
        }
    }
    Some(pages)
}
