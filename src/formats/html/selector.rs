use super::content::Selection;
use super::parse::Document;
use super::tag::Tag;
use crate::ExtractError;

/// Selectors per option, so a caller cannot make matching cost more than this per node.
const MAX_SELECTORS: usize = 64;
/// Compound selectors in one selector: one bit each in the matcher's state.
const MAX_STEPS: usize = 32;
const MAX_SELECTOR_BYTES: usize = 1024;

/// A list of CSS selectors: element names, `*`, `#id` and `.class`, joined by descendant
/// and child combinators.
#[derive(Debug, Default)]
pub(super) struct Selectors {
    alternatives: Vec<Vec<Step>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Step {
    /// Joined to the step before it by `>` rather than by a space.
    child: bool,
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

impl Selectors {
    pub(super) fn parse(selectors: &[String]) -> Result<Self, ExtractError> {
        let mut alternatives = Vec::new();
        for selector in selectors {
            let invalid = || ExtractError::InvalidSelector {
                selector: selector.clone(),
            };
            if selector.len() > MAX_SELECTOR_BYTES {
                return Err(invalid());
            }
            for alternative in selector.split(',') {
                alternatives.push(steps(alternative).ok_or_else(invalid)?);
                if alternatives.len() > MAX_SELECTORS {
                    return Err(invalid());
                }
            }
        }
        Ok(Self { alternatives })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.alternatives.is_empty()
    }

    /// Marks every node that any selector matches, in one pass per selector. Each node keeps
    /// the steps matched at it and the steps matched at it or an ancestor, so combinators
    /// never search back up the tree.
    pub(super) fn matches(&self, document: &Document) -> Vec<bool> {
        let count = document.nodes.len();
        let mut matched = vec![false; count];
        let mut at = vec![0u32; count];
        let mut within = vec![0u32; count];
        for steps in &self.alternatives {
            let last = 1u32 << (steps.len() - 1);
            for index in 1..count {
                let node = document.nodes[index];
                let parent = node.parent as usize;
                let mut here = 0u32;
                if node.tag != Tag::Text {
                    for (position, step) in steps.iter().enumerate() {
                        let reached = position == 0 || {
                            let before = 1u32 << (position - 1);
                            let state = if step.child {
                                at[parent]
                            } else {
                                within[parent]
                            };
                            state & before != 0
                        };
                        if reached && step.matches(document, index) {
                            here |= 1 << position;
                        }
                    }
                }
                at[index] = here;
                within[index] = here | within[parent];
                matched[index] |= here & last != 0;
            }
        }
        matched
    }
}

impl Step {
    fn matches(&self, document: &Document, index: usize) -> bool {
        let node = document.nodes[index];
        if self
            .tag
            .as_ref()
            .is_some_and(|tag| !node.has_name(tag.as_bytes()))
        {
            return false;
        }
        let (class, id) = document.names.get(index).copied().unwrap_or_default();
        if self
            .id
            .as_ref()
            .is_some_and(|wanted| document.str(id) != wanted)
        {
            return false;
        }
        let class = document.str(class);
        self.classes
            .iter()
            .all(|wanted| class.split_ascii_whitespace().any(|name| name == wanted))
    }
}

/// Parses one selector, or returns `None` for syntax outside the supported subset.
fn steps(selector: &str) -> Option<Vec<Step>> {
    let spaced = selector.replace('>', " > ");
    let mut steps = Vec::new();
    let mut child = false;
    let mut expect_step = true;
    for token in spaced.split_whitespace() {
        if token == ">" {
            if expect_step {
                return None;
            }
            child = true;
            expect_step = true;
            continue;
        }
        let mut step = compound(token)?;
        step.child = child;
        steps.push(step);
        child = false;
        expect_step = false;
    }
    (!expect_step && steps.len() <= MAX_STEPS).then_some(steps)
}

fn compound(token: &str) -> Option<Step> {
    let mut step = Step::default();
    let mut rest = token;
    if let Some(after) = rest.strip_prefix('*') {
        rest = after;
    } else {
        let length = identifier_length(rest);
        if length > 0 {
            step.tag = Some(rest[..length].to_ascii_lowercase());
            rest = &rest[length..];
        }
    }
    while let Some(marker) = rest.chars().next() {
        let after = &rest[1..];
        let length = identifier_length(after);
        if length == 0 {
            return None;
        }
        let name = after[..length].to_owned();
        match marker {
            '#' if step.id.is_none() => step.id = Some(name),
            '.' => step.classes.push(name),
            _ => return None,
        }
        rest = &after[length..];
    }
    Some(step)
}

fn identifier_length(text: &str) -> usize {
    text.char_indices()
        .find(|&(_, ch)| !(ch.is_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii()))
        .map_or(text.len(), |(at, _)| at)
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
        let document = parse(html, true);
        let selectors = Selectors::parse(&[selector.to_owned()]).expect("selector should parse");
        let matches = selectors.matches(&document);
        (0..document.nodes.len())
            .filter(|&index| matches[index])
            .map(|index| {
                let (class, id) = document.names[index];
                format!("{}#{}", document.str(class), document.str(id))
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
    fn child_combinators_backtrack_through_ancestors() {
        let html = "<div class='a'><div class='b'><div class='a'><p>x</p></div></div></div>";
        assert_eq!(matched(html, ".a > .b p").len(), 1);
        assert_eq!(matched(html, ".b > .a > p").len(), 1);
        assert!(matched(html, ".a > p > .b").is_empty());
    }

    #[test]
    fn rejects_syntax_outside_the_subset() {
        for selector in [
            "", "a >", "> a", "a > > b", "a:hover", "[href]", "a ~ b", "#a#b", ".",
        ] {
            assert!(
                Selectors::parse(&[selector.to_owned()]).is_err(),
                "{selector}"
            );
        }
        let long = "a ".repeat(MAX_STEPS + 1);
        assert!(Selectors::parse(&[long]).is_err());
    }
}
