use super::classify::Bound::{Anywhere, Prefix};
use super::classify::Keyword;
use super::content::Stat;
use super::parse::{DROPPED, Document, HIDDEN, ROLE_MAIN};
use super::tag::Tag;

/// What a product page shows besides the product: reviews, ratings and other products.
pub(super) const PRODUCT_CHROME: u32 = 1 << 25;

/// Class and id names of reviews, ratings and other products that start a word in a token,
/// from the names shops give them. Recommendations, related products, sign-up offers and
/// sponsored items are already junk on every page.
const PREFIXES: &str = "review rating cross-sell upsell similar a-carousel merch-module vi-ilcomp";

/// Names of other products that can sit anywhere in a token.
const INFIXES: &str = "recently-viewed also-bought also-viewed people-also you-may-also";

const PATHS: &str = "/products/ /product/ /dp/ /ip/ /pdp/ /listing/";

/// The names above as classifier keywords.
pub(super) fn keywords() -> impl Iterator<Item = Keyword> {
    let names = |names: &'static str, bound| {
        names
            .split_whitespace()
            .map(move |name| (name, bound, PRODUCT_CHROME))
    };
    names(PREFIXES, Prefix).chain(names(INFIXES, Anywhere))
}

/// Whether a lowercase path names a product.
pub(super) fn is_product_path(path: &str) -> bool {
    PATHS.split_whitespace().any(|known| path.contains(known))
}

/// The largest `<main>` or `role="main"` element, unless an article outside it holds more text
/// or it holds less than a tenth of the page's.
pub(super) fn main(document: &Document, stats: &[Stat]) -> Option<u32> {
    let nodes = &document.nodes;
    let visible = || {
        let mut index = 1;
        std::iter::from_fn(move || {
            while index < nodes.len() {
                let at = index;
                let node = nodes[at];
                if node.flags & (HIDDEN | DROPPED) != 0 {
                    index = node.end as usize;
                    continue;
                }
                index += 1;
                return Some(at as u32);
            }
            None
        })
    };
    let chars = |index: u32| stats[index as usize].chars;
    let main = visible()
        .filter(|&index| {
            nodes[index as usize].tag == Tag::Main || nodes[index as usize].flags & ROLE_MAIN != 0
        })
        .max_by_key(|&index| chars(index))?;
    let end = nodes[main as usize].end;
    let outweighed = visible().any(|index| {
        let node = nodes[index as usize];
        node.tag == Tag::Article && (index >= end || node.end <= main) && chars(index) > chars(main)
    });
    let slight = chars(main) * 10 < super::area::page_text(document, stats, main);
    (!outweighed && !slight).then_some(main)
}

#[cfg(test)]
mod tests {
    use super::super::classify::signals;
    use super::*;

    #[test]
    fn review_and_rating_names_match_at_a_word_start() {
        assert_ne!(signals(b"productReviews") & PRODUCT_CHROME, 0);
        assert_ne!(signals(b"star-rating") & PRODUCT_CHROME, 0);
        assert_eq!(
            signals(b"preview-image media-carousel decorating") & PRODUCT_CHROME,
            0
        );
    }
}
