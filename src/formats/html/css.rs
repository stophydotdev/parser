use std::borrow::Borrow;
use std::fmt;

use cssparser::ToCss;
use precomputed_hash::PrecomputedHash;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::bloom::BloomFilter;
use selectors::matching::{ElementSelectorFlags, MatchingContext};
use selectors::{OpaqueElement, SelectorImpl};

use super::parse::Document;
use super::tag::Tag;

/// The selector types for this crate's HTML tree: plain strings, and no pseudo-classes or
/// pseudo-elements that depend on a browser's state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Simple;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Text(String);

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl AsRef<str> for Text {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Text {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl ToCss for Text {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        cssparser::serialize_identifier(&self.0, dest)
    }
}

impl PrecomputedHash for Text {
    fn precomputed_hash(&self) -> u32 {
        self.0.bytes().fold(0x811c_9dc5, |hash: u32, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Never {}

impl ToCss for Never {
    fn to_css<W: fmt::Write>(&self, _: &mut W) -> fmt::Result {
        match *self {}
    }
}

impl selectors::parser::NonTSPseudoClass for Never {
    fn is_active_or_hover(&self) -> bool {
        match *self {}
    }

    fn is_user_action_state(&self) -> bool {
        match *self {}
    }
}

impl selectors::parser::PseudoElement for Never {}

impl SelectorImpl for Simple {
    type ExtraMatchingData<'a> = ();
    type AttrValue = Text;
    type Identifier = Text;
    type LocalName = Text;
    type NamespaceUrl = Text;
    type NamespacePrefix = Text;
    type BorrowedNamespaceUrl = str;
    type BorrowedLocalName = str;
    type NonTSPseudoClass = Never;
    type PseudoElement = Never;
}

pub(super) struct Parser;

impl<'i> selectors::parser::Parser<'i> for Parser {
    type Impl = Simple;
    type Error = selectors::parser::SelectorParseErrorKind;

    fn parse_is_and_where(&self) -> bool {
        true
    }

    fn parse_nth_child_of(&self) -> bool {
        true
    }
}

/// Each element's neighbouring elements, by node index, with 0 for none.
pub(super) struct Family {
    previous: Vec<u32>,
    next: Vec<u32>,
    first_child: Vec<u32>,
}

impl Family {
    pub(super) fn of(document: &Document) -> Self {
        let count = document.nodes.len();
        let mut family = Self {
            previous: vec![0; count],
            next: vec![0; count],
            first_child: vec![0; count],
        };
        let mut last_child = vec![0u32; count];
        for (index, node) in document.nodes.iter().enumerate().skip(1) {
            if node.tag == Tag::Text {
                continue;
            }
            let parent = node.parent as usize;
            let before = last_child[parent];
            if before == 0 {
                family.first_child[parent] = index as u32;
            } else {
                family.next[before as usize] = index as u32;
                family.previous[index] = before;
            }
            last_child[parent] = index as u32;
        }
        family
    }
}

#[derive(Clone, Copy)]
pub(super) struct Element<'a> {
    pub document: &'a Document,
    pub family: &'a Family,
    pub index: u32,
}

impl fmt::Debug for Element<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Element({})", self.index)
    }
}

impl Element<'_> {
    fn at(self, index: u32) -> Option<Self> {
        (index != 0).then_some(Self { index, ..self })
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        self.document.attribute(self.index as usize, name)
    }
}

impl selectors::Element for Element<'_> {
    type Impl = Simple;

    fn opaque(&self) -> OpaqueElement {
        OpaqueElement::new(&self.document.nodes[self.index as usize])
    }

    fn parent_element(&self) -> Option<Self> {
        self.at(self.document.nodes[self.index as usize].parent)
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }

    fn is_pseudo_element(&self) -> bool {
        false
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.at(self.family.previous[self.index as usize])
    }

    fn next_sibling_element(&self) -> Option<Self> {
        self.at(self.family.next[self.index as usize])
    }

    fn first_element_child(&self) -> Option<Self> {
        self.at(self.family.first_child[self.index as usize])
    }

    fn is_html_element_in_html_document(&self) -> bool {
        true
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.document.nodes[self.index as usize].has_name(name.as_bytes())
    }

    fn has_namespace(&self, namespace: &str) -> bool {
        namespace.is_empty() || namespace == "http://www.w3.org/1999/xhtml"
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.document.nodes[self.index as usize]
            .same_name(&other.document.nodes[other.index as usize])
    }

    fn attr_matches(
        &self,
        namespace: &NamespaceConstraint<&Text>,
        name: &Text,
        operation: &AttrSelectorOperation<&Text>,
    ) -> bool {
        if let NamespaceConstraint::Specific(namespace) = namespace
            && !namespace.0.is_empty()
        {
            return false;
        }
        self.attribute(&name.0)
            .is_some_and(|value| operation.eval_str(value))
    }

    fn match_non_ts_pseudo_class(&self, class: &Never, _: &mut MatchingContext<Simple>) -> bool {
        match *class {}
    }

    fn match_pseudo_element(&self, element: &Never, _: &mut MatchingContext<Simple>) -> bool {
        match *element {}
    }

    fn apply_selector_flags(&self, _: ElementSelectorFlags) {}

    fn is_link(&self) -> bool {
        let node = self.document.nodes[self.index as usize];
        matches!(node.tag, Tag::A | Tag::Area) && self.attribute("href").is_some()
    }

    fn is_html_slot_element(&self) -> bool {
        false
    }

    fn has_id(&self, id: &Text, case: CaseSensitivity) -> bool {
        self.attribute("id")
            .is_some_and(|value| case.eq(value.as_bytes(), id.0.as_bytes()))
    }

    fn has_class(&self, name: &Text, case: CaseSensitivity) -> bool {
        self.attribute("class").is_some_and(|value| {
            value
                .split_ascii_whitespace()
                .any(|class| case.eq(class.as_bytes(), name.0.as_bytes()))
        })
    }

    fn has_custom_state(&self, _: &Text) -> bool {
        false
    }

    fn imported_part(&self, _: &Text) -> Option<Text> {
        None
    }

    fn is_part(&self, _: &Text) -> bool {
        false
    }

    fn is_empty(&self) -> bool {
        let index = self.index as usize;
        let end = self.document.nodes[index].end as usize;
        self.document
            .nodes
            .get(index + 1..end)
            .unwrap_or_default()
            .iter()
            .all(|node| node.tag == Tag::Text && node.value.is_empty())
    }

    fn is_root(&self) -> bool {
        false
    }

    fn add_element_unique_hashes(&self, _: &mut BloomFilter) -> bool {
        false
    }
}
