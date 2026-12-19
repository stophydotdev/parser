use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};
use selectors::matching::matches_selector;
use selectors::parser::{ParseRelative, Selector, SelectorList};

use super::content::Selection;
use super::css::{Element, Family, Parser, Simple};
use super::parse::Document;
use super::tag::Tag;
use crate::{ParseError, Stop};

/// Selectors per option, so a caller cannot make matching cost more than this per node.
const MAX_SELECTORS: usize = 64;
const MAX_SELECTOR_BYTES: usize = 1024;
/// Elements matched between checks of [`crate::ParseOptions::stop`].
const STOP_EVERY: usize = 256;

/// A list of CSS selectors, compiled once.
#[derive(Debug, Default)]
pub(super) struct Selectors {
    list: Vec<Selector<Simple>>,
}

impl Selectors {
    pub(super) fn parse(selectors: &[String]) -> Result<Self, ParseError> {
        let mut list = Vec::new();
        for selector in selectors {
            let invalid = || ParseError::InvalidSelector {
                selector: selector.clone(),
            };
            if selector.len() > MAX_SELECTOR_BYTES {
                return Err(invalid());
            }
            let mut input = cssparser::Parser::new(selector);
            let parsed = SelectorList::parse(&Parser, &mut input, ParseRelative::No)
                .map_err(|_| invalid())?;
            list.extend(parsed.slice().iter().cloned());
            if list.len() > MAX_SELECTORS {
                return Err(invalid());
            }
        }
        Ok(Self { list })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Marks every element that any selector matches, checking `stop` as it goes, since a
    /// selector such as `.a ~ li` costs time with the square of a long list. The document must
    /// have been parsed with its attributes recorded.
    pub(super) fn matches(
        &self,
        document: &Document,
        family: &Family,
        stop: Option<&Stop>,
    ) -> Result<Vec<bool>, ParseError> {
        let mut caches = SelectorCaches::default();
        let mut context = MatchingContext::new(
            MatchingMode::Normal,
            None,
            &mut caches,
            QuirksMode::NoQuirks,
            NeedsSelectorFlags::No,
            MatchingForInvalidation::No,
        );
        let mut matched = vec![false; document.nodes.len()];
        for (index, node) in document.nodes.iter().enumerate().skip(1) {
            if index.is_multiple_of(STOP_EVERY) {
                crate::stop::check(stop)?;
            }
            if node.tag == Tag::Text {
                continue;
            }
            let element = Element {
                document,
                family,
                index: index as u32,
            };
            matched[index] = self
                .list
                .iter()
                .any(|selector| matches_selector(selector, 0, None, element, &mut context));
        }
        Ok(matched)
    }
}

/// Converts the outermost matched elements, in document order.
pub(super) fn selection(document: &Document, matched: &[bool]) -> Selection {
    let mut roots = Vec::new();
    let mut index = 1;
    while index < document.nodes.len() {
        if matched[index] {
            roots.push(index as u32);
            index = document.nodes[index].end as usize;
        } else {
            index += 1;
        }
    }
    Selection {
        roots,
        removed: vec![false; document.nodes.len()],
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    fn matched(html: &str, selector: &str) -> Vec<String> {
        let document = parse(html, true).unwrap();
        let selectors = Selectors::parse(&[selector.to_owned()]).expect("selector should parse");
        let matches = selectors
            .matches(&document, &Family::of(&document), None)
            .expect("nothing stops the match");
        (0..document.nodes.len())
            .filter(|&index| matches[index])
            .map(|index| {
                let class = document.attribute(index, "class").unwrap_or_default();
                let id = document.attribute(index, "id").unwrap_or_default();
                format!("{class}#{id}")
            })
            .collect()
    }

    #[test]
    fn matches_names_ids_classes_and_combinators() {
        let html = "<main class='page'><div class='post lead' id='a'><p class='x'>1</p>\
                    <section><p class='x'>2</p></section></div><p class='x' id='c'>3</p></main>";
        assert_eq!(matched(html, "div.post.lead"), ["post lead#a"]);
        assert_eq!(matched(html, "#c"), ["x#c"]);
        assert_eq!(matched(html, ".page p"), ["x#", "x#", "x#c"]);
        assert_eq!(matched(html, "div > p"), ["x#"]);
        assert_eq!(matched(html, "main > * > section p"), ["x#"]);
        assert_eq!(matched(html, "section, #c"), ["#", "x#c"]);
        assert!(matched(html, "span").is_empty());
    }

    #[test]
    fn matches_attributes_pseudo_classes_and_sibling_combinators() {
        let html = "<ul><li data-x class='a'>1</li><li data-kind='ad-top' class='b'>2</li>\
                    <li data-kind='story' lang='en-GB' class='c'>3</li><li class='d'>4</li></ul>";
        assert_eq!(matched(html, "[data-x]"), ["a#"]);
        assert_eq!(matched(html, "[data-kind=story]"), ["c#"]);
        assert_eq!(matched(html, "[data-kind^=ad]"), ["b#"]);
        assert_eq!(matched(html, "[data-kind*=tor]"), ["c#"]);
        assert_eq!(matched(html, "[lang|=en]"), ["c#"]);
        assert_eq!(matched(html, "li:not([data-kind])"), ["a#", "d#"]);
        assert_eq!(matched(html, "li:nth-child(2n)"), ["b#", "d#"]);
        assert_eq!(matched(html, "li:first-child"), ["a#"]);
        assert_eq!(matched(html, "li:last-child"), ["d#"]);
        assert_eq!(matched(html, ".a + li"), ["b#"]);
        assert_eq!(matched(html, ".b ~ li"), ["c#", "d#"]);
        assert_eq!(matched(html, "LI.A"), Vec::<String>::new());
        let spaced = "<div><p class='a'> </p><p class='b'></p></div>";
        assert_eq!(matched(spaced, "p:empty"), ["b#"]);
        assert!(matched(spaced, "|p").is_empty());
        assert_eq!(matched(html, "[DATA-X]"), ["a#"]);
    }

    #[test]
    fn a_stopped_parse_ends_a_long_match() {
        let html = format!("<ul>{}</ul>", "<li>x</li>".repeat(2_000));
        let document = parse(&html, true).unwrap();
        let selectors =
            Selectors::parse(&[".start ~ li".to_owned()]).expect("selector should parse");
        let stop = Stop::new();
        stop.stop();
        assert_eq!(
            selectors.matches(&document, &Family::of(&document), Some(&stop)),
            Err(ParseError::Stopped)
        );
    }

    #[test]
    fn child_combinators_backtrack_through_ancestors() {
        let html = "<div class='a'><div class='b'><div class='a'><p>x</p></div></div></div>";
        assert_eq!(matched(html, ".a > .b p").len(), 1);
        assert_eq!(matched(html, ".b > .a > p").len(), 1);
        assert!(matched(html, ".a > p > .b").is_empty());
    }

    #[test]
    fn rejects_invalid_and_state_dependent_selectors() {
        for selector in [
            "",
            "a >",
            "> a",
            "a > > b",
            "a:hover",
            "[=x]",
            ":is(p, :hover)",
            "article:has(p)",
            "#a#",
            ".",
            "a::before",
        ] {
            assert!(
                Selectors::parse(&[selector.to_owned()]).is_err(),
                "{selector}"
            );
        }
        let many = vec!["a".to_owned(); MAX_SELECTORS + 1];
        assert!(Selectors::parse(&many).is_err());
        assert!(Selectors::parse(&["a ".repeat(MAX_SELECTOR_BYTES)]).is_err());
    }
}
