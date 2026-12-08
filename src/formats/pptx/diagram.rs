use std::borrow::Cow;
use std::collections::HashMap;

use super::text::escape;
use super::xml::{Node, Result, Xml, attr, local, number};
use crate::model::{Block, ListItem};

struct Point {
    id: String,
    root: bool,
    text: String,
}

/// A SmartArt diagram's text as a nested list that follows its hierarchy.
pub(super) fn blocks(text: &str) -> Result<Vec<Block>> {
    let mut xml = Xml::new(text);
    let mut points = Vec::new();
    let mut children: HashMap<String, Vec<(i64, String)>> = HashMap::new();
    loop {
        match xml.next()? {
            Node::Open(element) | Node::Leaf(element) if local(&element) == "cxn" => {
                let kind = attr(&element, "type");
                if kind.is_none_or(|kind| kind == "parOf")
                    && let (Some(parent), Some(child)) =
                        (attr(&element, "srcId"), attr(&element, "destId"))
                {
                    children
                        .entry(parent.into_owned())
                        .or_default()
                        .push((number(&element, "srcOrd").unwrap_or(0), child.into_owned()));
                }
            }
            Node::Open(element) if local(&element) == "pt" => {
                let kind = attr(&element, "type").map(Cow::into_owned);
                let id = attr(&element, "modelId").unwrap_or_default().into_owned();
                let text = point_text(&mut xml)?;
                match kind.as_deref() {
                    None | Some("node" | "asst") => points.push(Point {
                        id,
                        root: false,
                        text,
                    }),
                    Some("doc") => points.push(Point {
                        id,
                        root: true,
                        text,
                    }),
                    Some(_) => {}
                }
            }
            Node::Eof => break,
            _ => {}
        }
    }
    for siblings in children.values_mut() {
        siblings.sort_by_key(|(order, _)| *order);
    }
    let items = list(&points, &children);
    Ok(if items.is_empty() {
        Vec::new()
    } else {
        vec![Block::List(items)]
    })
}

fn point_text(xml: &mut Xml) -> Result<String> {
    let mut paragraphs = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "t" if open && paragraphs.is_empty() => {
                paragraphs.push(xml.text()?);
                true
            }
            "t" if open => {
                let text = xml.text()?;
                if let Some(last) = paragraphs.last_mut() {
                    last.push_str(&text);
                }
                true
            }
            "p" => {
                paragraphs.push(String::new());
                false
            }
            _ => false,
        })
    })?;
    Ok(paragraphs
        .iter()
        .flat_map(|paragraph| paragraph.split_whitespace())
        .collect::<Vec<_>>()
        .join(" "))
}

fn list(points: &[Point], children: &HashMap<String, Vec<(i64, String)>>) -> Vec<ListItem> {
    let by_id: HashMap<&str, &Point> = points
        .iter()
        .map(|point| (point.id.as_str(), point))
        .collect();
    let mut items = Vec::new();
    let Some(root) = points.iter().find(|point| point.root) else {
        return points
            .iter()
            .filter(|point| !point.text.is_empty())
            .map(|point| item(0, &point.text))
            .collect();
    };
    let mut stack = vec![(root.id.as_str(), 0u8, true)];
    let mut visited = 0usize;
    while let Some((id, depth, is_root)) = stack.pop() {
        visited += 1;
        if visited > points.len() {
            break;
        }
        let mut child_depth = depth;
        if !is_root && let Some(point) = by_id.get(id).filter(|point| !point.text.is_empty()) {
            items.push(item(depth, &point.text));
            child_depth = depth.saturating_add(1);
        }
        for (_, child) in children.get(id).into_iter().flatten().rev() {
            if by_id.contains_key(child.as_str()) {
                stack.push((child, child_depth, false));
            }
        }
    }
    items
}

fn item(depth: u8, text: &str) -> ListItem {
    ListItem {
        depth,
        ordered: false,
        label: None,
        text: escape(text),
    }
}

#[cfg(test)]
mod tests {
    use super::blocks;
    use crate::model::{Block, ListItem};

    #[test]
    fn follows_the_diagram_hierarchy() {
        let data = r#"<dgm:dataModel xmlns:dgm="d" xmlns:a="a"><dgm:ptLst>
            <dgm:pt modelId="0" type="doc"><dgm:t><a:p><a:endParaRPr/></a:p></dgm:t></dgm:pt>
            <dgm:pt modelId="2"><dgm:t><a:p><a:r><a:t>Inspect</a:t></a:r></a:p></dgm:t></dgm:pt>
            <dgm:pt modelId="1"><dgm:t><a:p><a:r><a:t>Plan</a:t></a:r></a:p></dgm:t></dgm:pt>
            <dgm:pt modelId="3"><dgm:t><a:p><a:r><a:t>Ladders</a:t></a:r></a:p></dgm:t></dgm:pt>
            <dgm:pt modelId="9" type="sibTrans"><dgm:t><a:p><a:r><a:t>ignored</a:t></a:r></a:p></dgm:t></dgm:pt>
          </dgm:ptLst><dgm:cxnLst>
            <dgm:cxn modelId="a" srcId="0" destId="2" srcOrd="1"/>
            <dgm:cxn modelId="b" srcId="0" destId="1" srcOrd="0"/>
            <dgm:cxn modelId="c" srcId="2" destId="3" srcOrd="0"/>
            <dgm:cxn modelId="d" type="presOf" srcId="2" destId="9"/>
          </dgm:cxnLst></dgm:dataModel>"#;
        let item = |depth, text: &str| ListItem {
            depth,
            ordered: false,
            label: None,
            text: text.into(),
        };
        assert_eq!(
            blocks(data).unwrap(),
            [Block::List(vec![
                item(0, "Plan"),
                item(0, "Inspect"),
                item(1, "Ladders"),
            ])]
        );
    }
}
