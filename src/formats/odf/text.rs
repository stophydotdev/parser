use super::flow::{Flow, charts};
use super::package::Document;
use super::styles::Styles;
use super::{Budget, Paged};
use crate::ExtractError;

/// Converts a text document, splitting pages at explicit page breaks only.
pub(super) fn read(
    document: &mut Document<'_>,
    styles: &mut Styles,
) -> Result<Paged, ExtractError> {
    let mut flow = Flow::new(true, Budget::default());
    flow.charts = charts(document)?;
    document.read(styles, &mut flow)?;
    let mut pages: Vec<_> = (1..).zip(flow.finish()).collect();
    if pages.is_empty() {
        pages.push((1, Vec::new()));
    }
    Ok(Paged {
        total: pages.len(),
        pages,
    })
}
