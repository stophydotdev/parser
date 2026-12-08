use std::collections::HashMap;

use rayon::prelude::*;

use super::slide::{Content, MAX_SHAPES, Part, Rect};
use super::text::{own, text_blocks};
use super::{Loaded, parse};
use crate::ExtractError;
use crate::formats::ooxml::{Package, Relationships};
use crate::model::Block;
use crate::render;

/// Layout and master text can repeat on each slide even though it is read only once.
const MAX_TEMPLATE_WEIGHT: u64 = 64 << 20;

/// A parsed layout or master, and the master a layout inherits from.
pub(super) struct Template {
    pub part: Part,
    pub master: Option<String>,
    text: Vec<(Rect, Vec<Block>)>,
    weight: u64,
}

pub(super) type Templates = HashMap<String, Template>;

#[derive(Clone, Copy)]
pub(super) struct Layers<'a> {
    pub layout: Option<&'a Template>,
    pub master: Option<&'a Template>,
    hide_master: bool,
}

impl Layers<'_> {
    fn visible(&self) -> impl Iterator<Item = &Template> {
        self.layout
            .into_iter()
            .chain(self.master.filter(|_| !self.hide_master))
    }

    pub fn visible_text(&self) -> impl Iterator<Item = &(Rect, Vec<Block>)> {
        let layout = self.layout.iter().flat_map(|layout| &layout.text);
        let master = self
            .master
            .filter(|_| !self.hide_master)
            .into_iter()
            .flat_map(|master| &master.text)
            .filter(move |shape| !layout.clone().any(|overlay| overlay == *shape));
        self.layout
            .iter()
            .flat_map(|layout| &layout.text)
            .chain(master)
    }
}

pub(super) fn layers<'a>(slide: &Loaded, templates: &'a Templates) -> Layers<'a> {
    let layout = slide.layout.as_ref().and_then(|name| templates.get(name));
    let master = layout.and_then(|layout| templates.get(layout.master.as_ref()?));
    let hide_master = slide.part.hide_master_shapes
        || layout.is_some_and(|layout| layout.part.hide_master_shapes);
    Layers {
        layout,
        master,
        hide_master,
    }
}

/// The extra text repeated by shared slide parts counts against one limit for the extraction.
pub(super) fn check_budget<'a>(
    slides: impl Iterator<Item = &'a Loaded>,
    templates: &Templates,
) -> Result<(), ExtractError> {
    let mut remaining = MAX_TEMPLATE_WEIGHT;
    for slide in slides {
        let mut shapes = slide.part.shapes.len();
        for template in layers(slide, templates).visible() {
            shapes += template.text.len();
            if shapes > MAX_SHAPES {
                return Err(ExtractError::TooLarge);
            }
            remaining = remaining
                .checked_sub(template.weight)
                .ok_or(ExtractError::TooLarge)?;
        }
    }
    Ok(())
}

/// Parses layouts, or masters, in parallel.
pub(super) fn load_templates(
    package: &Package,
    names: Vec<String>,
    layouts: bool,
) -> Result<Vec<(String, Template)>, ExtractError> {
    names
        .into_par_iter()
        .map_init(
            || package.clone(),
            |package, name| Ok((name.clone(), template(package, &name, layouts)?)),
        )
        .collect()
}

fn template(package: &mut Package, name: &str, layout: bool) -> Result<Template, ExtractError> {
    let part = parse(package, name)?.unwrap_or_default();
    let paragraphs = || {
        part.shapes.iter().filter_map(|shape| {
            if shape.placeholder.is_none()
                && let Some(rect) = shape.rect
                && let Content::Text(paragraphs) = &shape.content
            {
                return Some((rect, &shape.levels, paragraphs));
            }
            None
        })
    };
    let linked = paragraphs()
        .flat_map(|(_, _, paragraphs)| paragraphs)
        .any(|paragraph| paragraph.runs.iter().any(|run| run.style.link.is_some()));
    let relationships = if layout || linked {
        package.relationships(name)?
    } else {
        Relationships::default()
    };
    let master = relationships.part("slideMaster").map(str::to_owned);
    let mut text = Vec::new();
    let mut weight = 0u64;
    for (rect, levels, paragraphs) in paragraphs() {
        let mut blocks = Vec::new();
        let style = |paragraph: &super::paragraph::Paragraph| {
            own(paragraph).or(levels[usize::from(paragraph.level)])
        };
        for paragraphs in paragraphs.split(|paragraph| paragraph.slide_number) {
            text_blocks(paragraphs, style, &relationships, &mut blocks);
        }
        if !blocks.is_empty() {
            weight = weight.saturating_add(
                (render::markdown(&blocks).len() + blocks.len() * size_of::<Block>()) as u64,
            );
            text.push((rect, blocks));
        }
    }
    Ok(Template {
        part,
        master,
        text,
        weight,
    })
}
