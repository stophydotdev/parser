use std::borrow::Cow;

use quick_xml::events::BytesStart;

use super::numbering::Scheme;
use super::xml::{
    MALFORMED, Node, Result, Xml, attr, attrs, integer, local, number, prefixed_attr, truthy,
};

#[derive(Debug, Default)]
pub(super) struct Paragraph {
    pub level: u8,
    pub slide_number: bool,
    pub bullet: Option<Bullet>,
    /// The text in runs of one style, with line breaks as `\n`.
    pub runs: Vec<Run>,
    /// The largest explicit font size of the paragraph's text, in hundredths of a point.
    pub size: Option<i64>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Run {
    pub text: String,
    pub style: Style,
}

/// Character formatting set directly on a run. Unset emphasis comes from the list style.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Style {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: bool,
    /// The relationship ID of the run's hyperlink.
    pub link: Option<String>,
}

impl Paragraph {
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.runs.iter().flat_map(|run| run.text.chars())
    }

    fn push(&mut self, text: String, style: &Style) {
        match self.runs.last_mut() {
            Some(run) if run.style == *style => run.text.push_str(&text),
            _ => self.runs.push(Run {
                text,
                style: style.clone(),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Bullet {
    None,
    Unordered,
    /// Automatic numbering in a scheme, counting from `start`.
    Ordered {
        scheme: Scheme,
        start: u32,
    },
}

/// What a list style or master text style sets for one indent level.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Level {
    pub bullet: Option<Bullet>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// Font size in hundredths of a point.
    pub size: Option<i64>,
}

impl Level {
    /// These settings, with those left unset taken from `other`.
    pub fn or(self, other: Self) -> Self {
        Self {
            bullet: self.bullet.or(other.bullet),
            bold: self.bold.or(other.bold),
            italic: self.italic.or(other.italic),
            size: self.size.or(other.size),
        }
    }
}

pub(super) type Levels = [Level; 9];

pub(super) fn text_body(xml: &mut Xml) -> Result<(Levels, Vec<Paragraph>)> {
    let mut own = Levels::default();
    let mut paragraphs = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "lstStyle" if open => {
                own = levels(xml)?;
                true
            }
            "p" if open => {
                paragraphs.push(paragraph(xml)?);
                true
            }
            "p" => {
                paragraphs.push(Paragraph::default());
                false
            }
            _ => false,
        })
    })?;
    Ok((own, paragraphs))
}

/// Bullets and emphasis per indent level from a list style or master text style.
pub(super) fn levels(xml: &mut Xml) -> Result<Levels> {
    let mut levels = Levels::default();
    let mut current = None;
    let mut depth = 0usize;
    loop {
        let (element, open) = match xml.next()? {
            Node::Open(element) => (element, true),
            Node::Leaf(element) => (element, false),
            Node::Close if depth == 0 => return Ok(levels),
            Node::Close => {
                depth -= 1;
                continue;
            }
            Node::Text(_) => continue,
            Node::Eof => return Err(MALFORMED),
        };
        if depth == 0 {
            current = level_index(&element);
        } else if let Some(level) = current.and_then(|level| levels.get_mut(level)) {
            if let Some(bullet) = bullet(&element) {
                level.bullet = Some(bullet);
            }
            if local(&element) == "defRPr" {
                let character = character(&element);
                level.bold = character.bold.or(level.bold);
                level.italic = character.italic.or(level.italic);
                level.size = character.size.or(level.size);
            }
        }
        depth += usize::from(open);
    }
}

/// Character properties of a run or list level.
#[derive(Default)]
struct Character {
    bold: Option<bool>,
    italic: Option<bool>,
    strike: bool,
    size: Option<i64>,
}

fn character(element: &BytesStart) -> Character {
    let [bold, italic, strike, size] = attrs(element, ["b", "i", "strike", "sz"]);
    Character {
        bold: bold.map(|value| truthy(&value)),
        italic: italic.map(|value| truthy(&value)),
        strike: strike.is_some_and(|value| value != "noStrike"),
        size: integer(size),
    }
}

fn level_index(element: &BytesStart) -> Option<usize> {
    let name = local(element);
    let digit = name.strip_prefix("lvl")?.strip_suffix("pPr")?;
    digit
        .parse::<usize>()
        .ok()
        .filter(|level| (1..=9).contains(level))
        .map(|level| level - 1)
}

fn bullet(element: &BytesStart) -> Option<Bullet> {
    match local(element) {
        "buNone" => Some(Bullet::None),
        "buChar" | "buBlip" => Some(Bullet::Unordered),
        "buAutoNum" => Some(Bullet::Ordered {
            scheme: Scheme::parse(&attr(element, "type").unwrap_or_default()),
            start: number(element, "startAt").map_or(1, |start| start.clamp(1, 32_767) as u32),
        }),
        _ => None,
    }
}

fn paragraph(xml: &mut Xml) -> Result<Paragraph> {
    let mut paragraph = Paragraph::default();
    let mut style = Style::default();
    let mut run_size = None;
    xml.descend(|xml, element, open| {
        if let Some(bullet) = bullet(element) {
            paragraph.bullet = Some(bullet);
        }
        Ok(match local(element) {
            "pPr" => {
                paragraph.level = number(element, "lvl")
                    .and_then(|level| u8::try_from(level.clamp(0, 8)).ok())
                    .unwrap_or(0);
                false
            }
            "r" | "fld" => {
                paragraph.slide_number |=
                    local(element) == "fld" && attr(element, "type").as_deref() == Some("slidenum");
                run_size = None;
                style = Style::default();
                false
            }
            "rPr" => {
                let character = character(element);
                run_size = character.size;
                style.bold = character.bold;
                style.italic = character.italic;
                style.strike = character.strike;
                false
            }
            "hlinkClick" => {
                style.link = prefixed_attr(element, "id")
                    .filter(|id| !id.trim().is_empty())
                    .map(Cow::into_owned);
                if open {
                    xml.skip(element)?;
                }
                open
            }
            "t" if open => {
                let mut text = xml.text()?;
                if text.contains('\u{b}') {
                    text = text.replace('\u{b}', "\n");
                }
                if !text.trim().is_empty() {
                    paragraph.size = paragraph.size.max(run_size);
                }
                paragraph.push(text, &style);
                true
            }
            "br" => {
                paragraph.push("\n".to_owned(), &style);
                if open {
                    xml.skip(element)?;
                }
                open
            }
            _ => false,
        })
    })?;
    Ok(paragraph)
}

/// Paragraph texts joined into one line.
pub(super) fn join(paragraphs: &[Paragraph]) -> String {
    let mut line = String::new();
    for paragraph in paragraphs {
        let text: String = paragraph.chars().collect();
        for word in text.split_whitespace() {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    line
}
