use super::content::Selection;
use super::css::Family;
use super::parse::{DROPPED, Document, HIDDEN};
use super::selector::Selectors;
use crate::{AttributeQuery, Attributes, ParseError, Stop};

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
        &self,
        document: &Document,
        family: &Family,
        selection: &Selection,
        stop: Option<&Stop>,
    ) -> Result<Vec<Attributes>, ParseError> {
        let mut kept = vec![false; document.nodes.len()];
        for &root in &selection.roots {
            let end = document.nodes[root as usize].end as usize;
            for index in root as usize..end {
                let node = document.nodes[index];
                kept[index] = !selection.removed[index]
                    && node.flags & (HIDDEN | DROPPED) == 0
                    && (index == root as usize || kept[node.parent as usize]);
            }
        }
        self.queries
            .iter()
            .map(|(query, selectors)| {
                let name = query.attribute.to_ascii_lowercase();
                let values = selectors
                    .matches(document, family, stop)?
                    .iter()
                    .enumerate()
                    .filter(|&(index, &matched)| matched && kept[index])
                    .filter_map(|(index, _)| document.attribute(index, &name))
                    .map(str::to_owned)
                    .collect();
                Ok(Attributes {
                    selector: query.selector.clone(),
                    attribute: query.attribute.clone(),
                    values,
                })
            })
            .collect()
    }
}
