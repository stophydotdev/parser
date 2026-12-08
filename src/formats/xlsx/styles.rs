use std::collections::HashMap;

use super::ExtractError;
use super::numfmt::{NumberFormat, builtin};
use super::xml::{Tag, walk};
use crate::formats::ooxml::{Xml, attr};

static GENERAL: NumberFormat = NumberFormat::GENERAL;

/// The number format of each cell style.
#[derive(Default)]
pub(super) struct Styles {
    formats: Vec<NumberFormat>,
    by_style: Vec<usize>,
}

impl Styles {
    pub(super) fn format(&self, style: usize) -> &NumberFormat {
        self.by_style
            .get(style)
            .and_then(|&index| self.formats.get(index))
            .unwrap_or(&GENERAL)
    }
}

pub(super) fn read(xml: &mut Xml<'_, '_>) -> Result<Styles, ExtractError> {
    let mut codes = HashMap::new();
    let mut style_ids = Vec::new();
    let mut in_cell_styles = false;
    walk(xml, |tag| match tag {
        Tag::Open(element) => match element.local_name().as_ref() {
            "numFmt" => {
                if let (Some(id), Some(code)) = (
                    attr(element, "numFmtId").and_then(|id| id.parse::<u32>().ok()),
                    attr(element, "formatCode"),
                ) {
                    codes.insert(id, code.into_owned());
                }
            }
            "cellXfs" => in_cell_styles = true,
            "xf" if in_cell_styles => style_ids.push(
                attr(element, "numFmtId")
                    .and_then(|id| id.parse::<u32>().ok())
                    .unwrap_or(0),
            ),
            _ => {}
        },
        Tag::Close("cellXfs") => in_cell_styles = false,
        Tag::Close(_) => {}
    })?;
    let mut styles = Styles::default();
    let mut parsed: HashMap<u32, usize> = HashMap::new();
    for id in style_ids {
        let index = *parsed.entry(id).or_insert_with(|| {
            let code = codes.get(&id).map(String::as_str).or_else(|| builtin(id));
            styles
                .formats
                .push(code.map_or(NumberFormat::GENERAL, NumberFormat::parse));
            styles.formats.len() - 1
        });
        styles.by_style.push(index);
    }
    Ok(styles)
}
