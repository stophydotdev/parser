use std::collections::HashMap;

use super::ExtractError;
use super::numfmt::{NumberFormat, builtin};
use super::xml::{Tag, walk};
use crate::formats::ooxml::{Xml, attr};
use crate::render::Emphasis;

static GENERAL: NumberFormat = NumberFormat::GENERAL;

/// The number format, font emphasis, and visibility of each cell style.
#[derive(Default)]
pub(super) struct Styles {
    formats: Vec<NumberFormat>,
    by_style: Vec<(usize, Look)>,
}

#[derive(Clone, Copy, Default)]
struct Look {
    emphasis: Emphasis,
    indented: bool,
    /// Text in its fill color, or white on no fill, such as a placeholder for screen readers.
    invisible: bool,
}

impl Styles {
    pub(super) fn format(&self, style: usize) -> &NumberFormat {
        self.by_style
            .get(style)
            .and_then(|&(index, _)| self.formats.get(index))
            .unwrap_or(&GENERAL)
    }

    pub(super) fn emphasis(&self, style: usize) -> Emphasis {
        self.look(style).emphasis
    }

    pub(super) fn invisible(&self, style: usize) -> bool {
        self.look(style).invisible
    }

    pub(super) fn indented(&self, style: usize) -> bool {
        self.look(style).indented
    }

    fn look(&self, style: usize) -> Look {
        self.by_style
            .get(style)
            .map_or_else(Look::default, |&(_, look)| look)
    }
}

/// Applies a run or font property element such as `<b/>` to `emphasis`.
pub(super) fn set_emphasis(emphasis: &mut Emphasis, name: &str, value: Option<&str>) {
    let on = value.is_none_or(|value| !matches!(value, "0" | "false"));
    match name {
        "b" => emphasis.bold = on,
        "i" => emphasis.italic = on,
        "strike" => emphasis.strike = on,
        _ => {}
    }
}

pub(super) fn read(xml: &mut Xml<'_, '_>) -> Result<Styles, ExtractError> {
    let mut codes = HashMap::new();
    let mut style_ids = Vec::new();
    let mut in_cell_styles = false;
    let mut fonts = Vec::new();
    let mut font: Option<(Emphasis, Option<Color>)> = None;
    let mut in_fonts = false;
    let mut fills: Vec<Option<Option<Color>>> = Vec::new();
    let mut fill: Option<Option<Option<Color>>> = None;
    walk(xml, |tag| match tag {
        Tag::Open(element) => match element.local_name().as_ref() {
            "fonts" => in_fonts = true,
            "font" if in_fonts => font = Some((Emphasis::default(), None)),
            name @ ("b" | "i" | "strike") => {
                if let Some((emphasis, _)) = &mut font {
                    set_emphasis(emphasis, name, attr(element, "val").as_deref());
                }
            }
            "color" => {
                if let Some((_, color)) = &mut font {
                    *color = Color::read(element);
                }
            }
            "fill" => fill = Some(None),
            "gradientFill" => {
                if let Some(fill) = &mut fill {
                    *fill = Some(None);
                }
            }
            "patternFill" => {
                if let Some(fill) = &mut fill {
                    *fill = match attr(element, "patternType").as_deref() {
                        None | Some("none") => None,
                        Some("solid") => Some(Some(Color::Unknown)),
                        Some(_) => Some(None),
                    };
                }
            }
            "fgColor" => {
                if let Some(Some(Some(color))) = &mut fill {
                    *color = Color::read(element).unwrap_or(Color::Unknown);
                }
            }
            "numFmt" => {
                if let (Some(id), Some(code)) = (
                    attr(element, "numFmtId").and_then(|id| id.parse::<u32>().ok()),
                    attr(element, "formatCode"),
                ) {
                    codes.insert(id, code.into_owned());
                }
            }
            "cellXfs" => in_cell_styles = true,
            "xf" if in_cell_styles => {
                let number = |name| {
                    attr(element, name)
                        .and_then(|id| id.parse::<u32>().ok())
                        .unwrap_or(0)
                };
                style_ids.push((
                    number("numFmtId"),
                    number("fontId"),
                    number("fillId"),
                    false,
                ));
            }
            "alignment" if in_cell_styles => {
                if let Some((_, _, _, indented)) = style_ids.last_mut() {
                    *indented = attr(element, "indent").is_some_and(|indent| indent != "0");
                }
            }
            _ => {}
        },
        Tag::Close("cellXfs") => in_cell_styles = false,
        Tag::Close("fonts") => in_fonts = false,
        Tag::Close("font") => fonts.extend(font.take()),
        Tag::Close("fill") => fills.extend(fill.take()),
        Tag::Close(_) => {}
    })?;
    let mut styles = Styles::default();
    let mut parsed: HashMap<u32, usize> = HashMap::new();
    for (id, font, fill, indented) in style_ids {
        let (emphasis, color) = fonts.get(font as usize).cloned().unwrap_or_default();
        let invisible = match fills.get(fill as usize).cloned().flatten() {
            None => color.as_ref().is_some_and(Color::is_white),
            Some(background) => background.is_some() && background == color,
        };
        let look = Look {
            emphasis,
            indented,
            invisible,
        };
        let index = *parsed.entry(id).or_insert_with(|| {
            let code = codes.get(&id).map(String::as_str).or_else(|| builtin(id));
            styles
                .formats
                .push(code.map_or(NumberFormat::GENERAL, NumberFormat::parse));
            styles.formats.len() - 1
        });
        styles.by_style.push((index, look));
    }
    Ok(styles)
}

/// A font or fill color, as far as telling text from its background needs.
#[derive(Clone, Debug, PartialEq)]
enum Color {
    Rgb(String),
    Theme(String, String),
    Indexed(String),
    Unknown,
}

impl Color {
    fn read(element: &quick_xml::events::BytesStart<'_>) -> Option<Self> {
        if let Some(rgb) = attr(element, "rgb") {
            let rgb = rgb.to_ascii_uppercase();
            return Some(Self::Rgb(rgb[rgb.len().saturating_sub(6)..].to_owned()));
        }
        if let Some(theme) = attr(element, "theme") {
            let tint = attr(element, "tint").unwrap_or_default();
            return Some(Self::Theme(theme.into_owned(), tint.into_owned()));
        }
        attr(element, "indexed").map(|index| Self::Indexed(index.into_owned()))
    }

    /// White: RGB white, the light theme color without a darkening tint, or the palette's white.
    fn is_white(&self) -> bool {
        match self {
            Self::Rgb(rgb) => rgb == "FFFFFF",
            Self::Theme(theme, tint) => {
                theme == "0" && tint.parse::<f64>().map_or(true, |tint| tint > -0.1)
            }
            Self::Indexed(index) => index == "1" || index == "9",
            Self::Unknown => false,
        }
    }
}
