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
        count(document, root)
            .is_some_and(|count| pages(document, root).is_some_and(|pages| pages.len() == count))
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

/// Every page's object, in order, with its index.
pub(super) fn indexes(document: &PdfDocument) -> HashMap<ObjectRef, u32> {
    let pages = root(document).and_then(|root| pages(document, root));
    pages.unwrap_or_default().into_iter().zip(0..).collect()
}

/// The pages under a node in order, or nothing when part of the tree is unreadable or repeats.
fn pages(document: &PdfDocument, root: ObjectRef) -> Option<Vec<ObjectRef>> {
    let mut left = vec![root];
    let mut seen = HashSet::new();
    let mut pages = Vec::new();
    while let Some(next) = left.pop() {
        if !seen.insert(next) {
            return None;
        }
        let node = node(document, next)?;
        match node.get("Type")?.as_name()? {
            "Page" => pages.push(next),
            "Pages" => {
                for kid in node.get("Kids")?.as_array()?.iter().rev() {
                    left.push(kid.as_reference()?);
                }
            }
            _ => return None,
        }
    }
    Some(pages)
}

/// Where pdf_oxide finds each page of a damaged tree. It passes over a page it cannot read and
/// gives that page's number to the next one, so such a page is nothing here and the others keep
/// their numbers. Empty when the tree does not lead to as many pages as it says there are.
pub(super) fn places(document: &PdfDocument, total: usize) -> Vec<Option<usize>> {
    let mut left: Vec<ObjectRef> = root(document).into_iter().collect();
    let mut seen = HashSet::new();
    let mut places = Vec::new();
    let mut readable = 0;
    while let Some(next) = left.pop() {
        let node = node(document, next).filter(|_| seen.insert(next));
        let kind = node.as_ref().and_then(|node| node.get("Type")?.as_name());
        let kids = node.as_ref().and_then(|node| node.get("Kids")?.as_array());
        match (kind, kids) {
            (Some("Page"), _) => {
                places.push(Some(readable));
                readable += 1;
            }
            (Some("Pages"), Some(kids)) => {
                left.extend(kids.iter().rev().filter_map(Object::as_reference));
            }
            _ => places.push(None),
        }
    }
    if places.len() == total {
        places
    } else {
        Vec::new()
    }
}
