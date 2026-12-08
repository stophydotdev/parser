use std::borrow::Cow;
use std::collections::HashMap;

use quick_xml::events::BytesStart;

use super::xml::{attribute, attributes, length};
use crate::render::Emphasis;

/// Parent chains longer than this are treated as cycles.
const MAX_PARENTS: usize = 32;
/// Levels an ODF list style defines.
pub(super) const LIST_LEVELS: usize = 10;

/// The style definitions of a document that change what its Markdown shows.
#[derive(Default)]
pub(super) struct Styles {
    paragraph: HashMap<String, Style>,
    text: HashMap<String, Style>,
    table: HashMap<String, Style>,
    page: HashMap<String, Style>,
    paragraph_default: Style,
    lists: HashMap<String, ListStyle>,
    outline: Option<String>,
    masters: HashMap<String, String>,
    layouts: HashMap<String, (f64, f64)>,
    reading: Vec<Reading>,
    /// Whether the section being read holds automatic styles.
    pub automatic: bool,
    /// Whether the part being read is a package's `styles.xml`, whose automatic styles only
    /// its master pages, headers and footers use.
    pub master_part: bool,
}

#[derive(Clone, Default)]
struct Style {
    parent: Option<String>,
    title: bool,
    outline_level: Option<u8>,
    list_style: Option<String>,
    master_page: bool,
    break_before: Option<bool>,
    break_after: Option<bool>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    hidden: Option<bool>,
    /// Font size in millimeters.
    size: Option<f64>,
}

/// What a list style shows before items at one level.
#[derive(Clone, Debug, Default)]
pub(super) struct Level {
    pub marker: Marker,
    pub prefix: String,
    pub suffix: String,
    pub start: u32,
    /// How many levels, ending with this one, the number shows, as in `2.1.3`.
    pub display_levels: u8,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Marker {
    #[default]
    None,
    Bullet,
    Number(NumberFormat),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NumberFormat {
    Decimal,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ListStyle {
    pub levels: [Level; LIST_LEVELS],
}

/// A paragraph style with its parents applied.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Paragraph<'s> {
    pub emphasis: Emphasis,
    pub heading: Option<u8>,
    pub list_style: Option<&'s str>,
    pub break_before: bool,
    pub break_after: bool,
    pub hidden: bool,
    /// Font size in millimeters, when a style sets an absolute one.
    pub size: Option<f64>,
}

/// The character formatting a text style sets; unset fields inherit from the enclosing text.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Text {
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    pub hidden: bool,
    pub size: Option<f64>,
}

impl Text {
    pub(super) fn apply(self, emphasis: Emphasis) -> Emphasis {
        Emphasis {
            bold: self.bold.unwrap_or(emphasis.bold),
            italic: self.italic.unwrap_or(emphasis.italic),
            strike: self.strike.unwrap_or(emphasis.strike),
        }
    }
}

/// Where the style reader is inside a style definition.
enum Reading {
    Style(Family, String, Style),
    List(String, Box<ListStyle>),
    Layout(String),
    Other,
}

#[derive(Clone, Copy, PartialEq)]
enum Family {
    Paragraph,
    Text,
    Table,
    Page,
    Default,
}

impl Styles {
    pub(super) fn paragraph(&self, name: Option<&str>) -> Paragraph<'_> {
        let mut resolved = Style::default();
        let mut list_style = None;
        let mut title = false;
        let mut master_page = false;
        let chain = chain(&self.paragraph, name).chain(std::iter::once(&self.paragraph_default));
        for (index, style) in chain.enumerate() {
            inherit(&mut resolved, style);
            title |= style.title;
            master_page |= index == 0 && style.master_page;
            list_style = list_style.or(style.list_style.as_deref());
        }
        let heading = resolved.outline_level.or(title.then_some(1));
        Paragraph {
            emphasis: Emphasis {
                bold: resolved.bold.unwrap_or(false),
                italic: resolved.italic.unwrap_or(false),
                strike: resolved.strike.unwrap_or(false),
            },
            heading: heading.filter(|level| *level > 0).map(|level| level.min(6)),
            list_style,
            break_before: resolved.break_before.unwrap_or(false) || master_page,
            break_after: resolved.break_after.unwrap_or(false),
            hidden: resolved.hidden.unwrap_or(false),
            size: resolved.size,
        }
    }

    pub(super) fn text(&self, name: Option<&str>) -> Text {
        let mut resolved = Style::default();
        for style in chain(&self.text, name) {
            inherit(&mut resolved, style);
        }
        Text {
            bold: resolved.bold,
            italic: resolved.italic,
            strike: resolved.strike,
            hidden: resolved.hidden.unwrap_or(false),
            size: resolved.size,
        }
    }

    /// Whether a table starts or ends a page, and whether it is hidden.
    pub(super) fn table(&self, name: Option<&str>) -> (bool, bool, bool) {
        let mut resolved = Style::default();
        for style in chain(&self.table, name) {
            inherit(&mut resolved, style);
        }
        (
            resolved.break_before.unwrap_or(false),
            resolved.break_after.unwrap_or(false),
            resolved.hidden.unwrap_or(false),
        )
    }

    /// Whether a drawing page style hides its slide.
    pub(super) fn hidden_page(&self, name: Option<&str>) -> bool {
        chain(&self.page, name).any(|style| style.hidden == Some(true))
    }

    pub(super) fn list(&self, name: &str) -> Option<&ListStyle> {
        self.lists.get(name)
    }

    /// The outline style that numbers headings, by name.
    pub(super) fn outline(&self) -> Option<&str> {
        self.outline.as_deref()
    }

    /// The page size of a master page, in millimeters.
    pub(super) fn page_size(&self, master: &str) -> Option<(f64, f64)> {
        self.layouts.get(self.masters.get(master)?).copied()
    }

    /// Reads one element of a styles section and returns whether to visit its content.
    pub(super) fn open(&mut self, element: &BytesStart<'_>) -> bool {
        if self.master_part
            && self.automatic
            && self.reading.is_empty()
            && element.name().as_ref() != "style:page-layout"
        {
            return false;
        }
        let name = || attribute(element, "style:name").map(Cow::into_owned);
        let reading = match element.name().as_ref() {
            kind @ ("style:style" | "style:default-style") => {
                let Some((family, name, style)) = style(element, kind == "style:default-style")
                else {
                    return false;
                };
                Reading::Style(family, name, style)
            }
            "text:list-style" | "text:outline-style" => {
                let Some(name) = name() else { return false };
                if element.name().as_ref() == "text:outline-style" {
                    self.outline = Some(name.clone());
                }
                Reading::List(name, Box::default())
            }
            "style:paragraph-properties"
            | "style:table-properties"
            | "style:text-properties"
            | "style:drawing-page-properties" => {
                if let Some(Reading::Style(_, _, style)) = self.reading.last_mut() {
                    properties(element, style);
                }
                Reading::Other
            }
            "text:list-level-style-number"
            | "text:list-level-style-bullet"
            | "text:list-level-style-image"
            | "text:outline-level-style" => {
                if let Some(Reading::List(_, list)) = self.reading.last_mut()
                    && let Some((index, level)) = level(element)
                {
                    list.levels[index] = level;
                }
                Reading::Other
            }
            "style:page-layout" => match name() {
                Some(name) => Reading::Layout(name),
                None => return false,
            },
            "style:page-layout-properties" => {
                if let Some(Reading::Layout(name)) = self.reading.last()
                    && let (Some(width), Some(height)) = (
                        attribute(element, "fo:page-width").and_then(|value| length(&value)),
                        attribute(element, "fo:page-height").and_then(|value| length(&value)),
                    )
                {
                    self.layouts.insert(name.clone(), (width, height));
                }
                Reading::Other
            }
            "style:master-page" => {
                if let (Some(name), Some(layout)) =
                    (name(), attribute(element, "style:page-layout-name"))
                {
                    self.masters.insert(name, layout.into_owned());
                }
                return false;
            }
            _ => return false,
        };
        self.reading.push(reading);
        true
    }

    pub(super) fn close(&mut self) {
        match self.reading.pop() {
            Some(Reading::Style(family, name, style)) => {
                let map = match family {
                    Family::Default => {
                        self.paragraph_default = style;
                        return;
                    }
                    Family::Paragraph => &mut self.paragraph,
                    Family::Text => &mut self.text,
                    Family::Table => &mut self.table,
                    Family::Page => &mut self.page,
                };
                map.insert(name, style);
            }
            Some(Reading::List(name, list)) => {
                self.lists.insert(name, *list);
            }
            _ => {}
        }
    }
}

/// A style followed by its ancestors, nearest first.
fn chain<'s>(
    styles: &'s HashMap<String, Style>,
    name: Option<&str>,
) -> impl Iterator<Item = &'s Style> {
    let mut next = name.and_then(|name| styles.get(name));
    std::iter::from_fn(move || {
        let style = next?;
        next = style
            .parent
            .as_deref()
            .and_then(|parent| styles.get(parent));
        Some(style)
    })
    .take(MAX_PARENTS)
}

fn inherit(resolved: &mut Style, style: &Style) {
    resolved.outline_level = resolved.outline_level.or(style.outline_level);
    resolved.break_before = resolved.break_before.or(style.break_before);
    resolved.break_after = resolved.break_after.or(style.break_after);
    resolved.bold = resolved.bold.or(style.bold);
    resolved.italic = resolved.italic.or(style.italic);
    resolved.strike = resolved.strike.or(style.strike);
    resolved.hidden = resolved.hidden.or(style.hidden);
    resolved.size = resolved.size.or(style.size);
}

/// A style definition's family, name and own settings, for the families the Markdown uses.
fn style(element: &BytesStart<'_>, default: bool) -> Option<(Family, String, Style)> {
    let mut family = None;
    let mut name = String::new();
    let mut style = Style::default();
    for (key, value) in attributes(
        element,
        &[
            "style:family",
            "style:name",
            "style:display-name",
            "style:parent-style-name",
            "style:default-outline-level",
            "style:list-style-name",
            "style:master-page-name",
        ],
    ) {
        match key {
            "style:family" => {
                family = match (&*value, default) {
                    ("paragraph", true) => Some(Family::Default),
                    ("paragraph", false) => Some(Family::Paragraph),
                    ("text", false) => Some(Family::Text),
                    ("table", false) => Some(Family::Table),
                    ("drawing-page", false) => Some(Family::Page),
                    _ => None,
                };
            }
            "style:name" => {
                style.title |= value == "Title";
                name = value.into_owned();
            }
            "style:display-name" => style.title |= value == "Title",
            "style:parent-style-name" => style.parent = Some(value.into_owned()),
            "style:default-outline-level" => style.outline_level = value.trim().parse().ok(),
            "style:list-style-name" if !value.is_empty() => {
                style.list_style = Some(value.into_owned());
            }
            "style:master-page-name" => style.master_page = !value.is_empty(),
            _ => {}
        }
    }
    Some((family?, name, style))
}

/// Reads the paragraph, table, text and drawing page properties the Markdown depends on.
fn properties(element: &BytesStart<'_>, style: &mut Style) {
    for (key, value) in attributes(
        element,
        &[
            "fo:break-before",
            "fo:break-after",
            "table:display",
            "presentation:visibility",
            "text:display",
            "fo:font-weight",
            "fo:font-style",
            "style:text-line-through-style",
            "fo:font-size",
        ],
    ) {
        let value = value.trim();
        match key {
            "fo:break-before" => style.break_before = Some(value == "page"),
            "fo:break-after" => style.break_after = Some(value == "page"),
            "table:display" => style.hidden = Some(value == "false"),
            "presentation:visibility" => style.hidden = Some(value == "hidden"),
            "text:display" => style.hidden = Some(value == "none"),
            "fo:font-weight" => {
                style.bold =
                    Some(value == "bold" || value.parse::<u32>().is_ok_and(|weight| weight >= 600));
            }
            "fo:font-style" => style.italic = Some(matches!(value, "italic" | "oblique")),
            "style:text-line-through-style" => style.strike = Some(value != "none"),
            "fo:font-size" => style.size = length(value).or(style.size),
            _ => {}
        }
    }
}

/// A list level's index and what it shows before its items.
fn level(element: &BytesStart<'_>) -> Option<(usize, Level)> {
    let bullet = matches!(
        element.name().as_ref(),
        "text:list-level-style-bullet" | "text:list-level-style-image"
    );
    let mut index = None;
    let mut level = Level {
        marker: if bullet { Marker::Bullet } else { Marker::None },
        start: 1,
        display_levels: 1,
        ..Level::default()
    };
    for (key, value) in attributes(
        element,
        &[
            "text:level",
            "style:num-format",
            "style:num-prefix",
            "style:num-suffix",
            "text:start-value",
            "text:display-levels",
        ],
    ) {
        match key {
            "text:level" => {
                index = value
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .and_then(|level| level.checked_sub(1))
                    .filter(|index| *index < LIST_LEVELS);
            }
            "style:num-format" if !bullet => {
                level.marker = match value.trim() {
                    "a" => Marker::Number(NumberFormat::LowerLetter),
                    "A" => Marker::Number(NumberFormat::UpperLetter),
                    "i" => Marker::Number(NumberFormat::LowerRoman),
                    "I" => Marker::Number(NumberFormat::UpperRoman),
                    "" => Marker::None,
                    _ => Marker::Number(NumberFormat::Decimal),
                };
            }
            "style:num-prefix" => level.prefix = value.into_owned(),
            "style:num-suffix" => level.suffix = value.into_owned(),
            "text:start-value" => level.start = value.trim().parse().unwrap_or(1),
            "text:display-levels" => level.display_levels = value.trim().parse().unwrap_or(1),
            _ => {}
        }
    }
    Some((index?, level))
}

impl NumberFormat {
    pub(super) fn format(self, number: u32) -> String {
        match self {
            Self::Decimal => number.to_string(),
            Self::LowerLetter => letters(number),
            Self::UpperLetter => letters(number).to_uppercase(),
            Self::LowerRoman => roman(number),
            Self::UpperRoman => roman(number).to_uppercase(),
        }
    }
}

/// `a` to `z`, then `aa`, `bb` and so on, as office suites letter lists.
fn letters(number: u32) -> String {
    if number == 0 {
        return "0".to_owned();
    }
    let index = (number - 1) % 26;
    let repeat = ((number - 1) / 26 + 1).min(64) as usize;
    let letter = char::from(b'a' + index as u8);
    std::iter::repeat_n(letter, repeat).collect()
}

const NUMERALS: [(u32, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];

fn roman(number: u32) -> String {
    if number == 0 || number >= 4000 {
        return number.to_string();
    }
    let mut rest = number;
    let mut output = String::new();
    for (value, numeral) in NUMERALS {
        while rest >= value {
            output.push_str(numeral);
            rest -= value;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_list_numbers() {
        assert_eq!(NumberFormat::LowerLetter.format(1), "a");
        assert_eq!(NumberFormat::LowerLetter.format(28), "bb");
        assert_eq!(NumberFormat::UpperRoman.format(1994), "MCMXCIV");
        assert_eq!(NumberFormat::LowerRoman.format(4), "iv");
        assert_eq!(NumberFormat::Decimal.format(12), "12");
    }
}
