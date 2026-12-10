use super::content::Selection;
use super::css::Family;
use super::parse::Document;
use super::selector::Selectors;
use crate::{AttributeQuery, Attributes, ParseError};

/// The compiled selectors of [`crate::ParseOptions::attributes`], in their order.
pub(super) struct Queries {
    queries: Vec<(AttributeQuery, Selectors)>,
}

impl Queries {
    pub(super) fn parse(queries: Vec<AttributeQuery>) -> Result<Self, ParseError> {
        let queries = queries
            .into_iter()
            .map(|query| {
                let selectors = Selectors::parse(std::slice::from_ref(&query.selector))?;
                Ok((query, selectors))
            })
            .collect::<Result<_, ParseError>>()?;
        Ok(Self { queries })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.queries.is_empty()
    }

    /// Reads each query's attribute from the matched elements in the converted content.
    pub(super) fn read(
        self,
        document: &Document,
        family: &Family,
        selection: &Selection,
    ) -> Vec<Attributes> {
        let mut kept = vec![false; document.nodes.len()];
        for &root in &selection.roots {
            let end = document.nodes[root as usize].end as usize;
            for index in root as usize..end {
                kept[index] = !selection.removed[index]
                    && (index == root as usize || kept[document.nodes[index].parent as usize]);
            }
        }
        self.queries
            .into_iter()
            .map(|(query, selectors)| {
                let name = query.attribute.to_ascii_lowercase();
                let values = selectors
                    .matches(document, family)
                    .iter()
                    .enumerate()
                    .filter(|&(index, &matched)| matched && kept[index])
                    .filter_map(|(index, _)| document.attribute(index, &name))
                    .map(str::to_owned)
                    .collect();
                Attributes {
                    selector: query.selector,
                    attribute: query.attribute,
                    values,
                }
            })
            .collect()
    }
}
