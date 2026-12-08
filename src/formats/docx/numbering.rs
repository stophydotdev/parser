use std::borrow::Cow;
use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::styles::Styles;
use super::xml::{is_on, next, number, skip};
use crate::ExtractError;
use crate::formats::ooxml::attr;

const LEVELS: usize = 9;
/// The longest level text and label kept, so one definition cannot inflate every list item.
const MAX_LEVEL_TEXT: usize = 64;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::formats) enum NumberFormat {
    #[default]
    Decimal,
    DecimalZero,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    Ordinal,
    Chicago,
    Bullet,
    None,
}

impl NumberFormat {
    pub(super) fn parse(value: &str) -> Self {
        match value {
            "decimalZero" => Self::DecimalZero,
            "lowerLetter" => Self::LowerLetter,
            "upperLetter" => Self::UpperLetter,
            "lowerRoman" => Self::LowerRoman,
            "upperRoman" => Self::UpperRoman,
            "ordinal" => Self::Ordinal,
            "chicago" => Self::Chicago,
            "bullet" => Self::Bullet,
            "none" => Self::None,
            _ => Self::Decimal,
        }
    }

    pub(in crate::formats) fn format(self, number: u32) -> String {
        match self {
            Self::DecimalZero if number < 10 => format!("0{number}"),
            Self::LowerLetter | Self::UpperLetter if (1..=780).contains(&number) => {
                let letter = char::from(b'a' + ((number - 1) % 26) as u8);
                let letter = if self == Self::UpperLetter {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                };
                std::iter::repeat_n(letter, ((number - 1) / 26 + 1) as usize).collect()
            }
            Self::LowerRoman | Self::UpperRoman if (1..4000).contains(&number) => {
                let roman = roman(number);
                if self == Self::UpperRoman {
                    roman
                } else {
                    roman.to_ascii_lowercase()
                }
            }
            Self::Ordinal => {
                let suffix = match (number % 10, number % 100) {
                    (_, 11..=13) => "th",
                    (1, _) => "st",
                    (2, _) => "nd",
                    (3, _) => "rd",
                    _ => "th",
                };
                format!("{number}{suffix}")
            }
            Self::Chicago if (1..=40).contains(&number) => {
                let symbol = ["*", "†", "‡", "§"][((number - 1) % 4) as usize];
                symbol.repeat(((number - 1) / 4 + 1) as usize)
            }
            Self::Bullet | Self::None => String::new(),
            _ => number.to_string(),
        }
    }
}

fn roman(mut number: u32) -> String {
    const NUMERALS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut output = String::new();
    for (value, numeral) in NUMERALS {
        while number >= value {
            output.push_str(numeral);
            number -= value;
        }
    }
    output
}

#[derive(Clone, Debug, Default)]
struct Level {
    start: u32,
    format: NumberFormat,
    text: String,
    keeps_counting: bool,
    legal: bool,
}

#[derive(Clone, Debug, Default)]
struct Abstract {
    levels: [Level; LEVELS],
    style_link: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct Instance {
    abstract_id: u32,
    starts: [Option<u32>; LEVELS],
    levels: [Option<Level>; LEVELS],
}

impl Instance {
    fn restarts(&self) -> bool {
        self.starts.iter().any(Option::is_some) || self.levels.iter().any(Option::is_some)
    }
}

#[derive(Debug, Default)]
pub(super) struct Numbering {
    abstracts: HashMap<u32, Abstract>,
    instances: HashMap<u32, Instance>,
}

enum Target {
    Abstract(u32, Abstract),
    Instance(u32, Instance),
}

impl Numbering {
    pub(super) fn parse(xml: &str, styles: &Styles) -> Result<Self, ExtractError> {
        let mut reader = Reader::from_str(xml);
        let mut numbering = Self::default();
        let mut target: Option<Target> = None;
        let mut override_level: Option<usize> = None;
        let mut level: Option<(usize, Level)> = None;
        loop {
            let event = next(&mut reader)?;
            let (Event::Start(element) | Event::Empty(element)) = &event else {
                if let Event::End(element) = &event {
                    match element.local_name().as_ref() {
                        "lvl" => match (level.take(), &mut target) {
                            (Some((index, level)), Some(Target::Abstract(_, definition))) => {
                                definition.levels[index] = level;
                            }
                            (Some((index, level)), Some(Target::Instance(_, instance))) => {
                                instance.levels[index] = Some(level);
                            }
                            _ => {}
                        },
                        "lvlOverride" => override_level = None,
                        "abstractNum" | "num" => match target.take() {
                            Some(Target::Abstract(id, definition)) => {
                                numbering.abstracts.insert(id, definition);
                            }
                            Some(Target::Instance(id, instance)) => {
                                numbering.instances.insert(id, instance);
                            }
                            None => {}
                        },
                        _ => {}
                    }
                } else if matches!(event, Event::Eof) {
                    break;
                }
                continue;
            };
            let value = || attr(element, "val");
            match element.local_name().as_ref() {
                "abstractNum" => {
                    let id = attr(element, "abstractNumId").and_then(|id| id.parse().ok());
                    target = id.map(|id| Target::Abstract(id, Abstract::default()));
                }
                "num" => {
                    let id = attr(element, "numId").and_then(|id| id.parse().ok());
                    target = id.map(|id| Target::Instance(id, Instance::default()));
                }
                "abstractNumId" => {
                    if let Some(Target::Instance(_, instance)) = &mut target {
                        instance.abstract_id = number(element).unwrap_or_default();
                    }
                }
                "numStyleLink" => {
                    if let Some(Target::Abstract(_, definition)) = &mut target {
                        definition.style_link = value().map(Cow::into_owned);
                    }
                }
                "lvlOverride" => {
                    override_level = attr(element, "ilvl").and_then(|index| index.parse().ok())
                }
                "startOverride" => {
                    if let (Some(index), Some(Target::Instance(_, instance))) =
                        (override_level, &mut target)
                        && index < LEVELS
                    {
                        instance.starts[index] = number(element);
                    }
                }
                "lvl" => {
                    let index = attr(element, "ilvl")
                        .and_then(|index| index.parse::<usize>().ok())
                        .or(override_level)
                        .filter(|index| *index < LEVELS);
                    level = index.map(|index| (index, Level::default()));
                }
                "pPr" | "rPr" if matches!(event, Event::Start(_)) => skip(&mut reader, element)?,
                name => {
                    if let Some((_, level)) = &mut level {
                        match name {
                            "start" => level.start = number(element).unwrap_or_default(),
                            "numFmt" => {
                                level.format = NumberFormat::parse(&value().unwrap_or_default())
                            }
                            "lvlText" => {
                                let text = value().unwrap_or_default();
                                level.text = text.chars().take(MAX_LEVEL_TEXT).collect();
                            }
                            "lvlRestart" => {
                                level.keeps_counting = number::<u32>(element) == Some(0)
                            }
                            "isLgl" => level.legal = is_on(element),
                            _ => {}
                        }
                    }
                }
            }
        }
        numbering.link_styles(styles);
        Ok(numbering)
    }

    fn link_styles(&mut self, styles: &Styles) {
        let links: Vec<(u32, u32)> = self
            .abstracts
            .iter()
            .filter_map(|(id, definition)| {
                let style = styles.get(definition.style_link.as_deref()?)?;
                let instance = self.instances.get(&style.paragraph.numbering?)?;
                (instance.abstract_id != *id).then_some((*id, instance.abstract_id))
            })
            .collect();
        for (id, source) in links {
            if let Some(levels) = self
                .abstracts
                .get(&source)
                .map(|source| source.levels.clone())
            {
                self.abstracts.entry(id).or_default().levels = levels;
            }
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Marker {
    Bullet,
    Number(String),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Counter {
    Abstract(u32),
    Instance(u32),
}

#[derive(Debug)]
pub(super) struct Counters<'a> {
    numbering: &'a Numbering,
    values: HashMap<Counter, [Option<u32>; LEVELS]>,
}

impl<'a> Counters<'a> {
    pub(super) fn new(numbering: &'a Numbering) -> Self {
        Self {
            numbering,
            values: HashMap::new(),
        }
    }

    /// Advances list `id` at `level` and returns the marker its paragraph shows.
    pub(super) fn next(&mut self, id: u32, level: u8) -> Option<Marker> {
        let instance = self.numbering.instances.get(&id)?;
        let definition = self.numbering.abstracts.get(&instance.abstract_id)?;
        let level = usize::from(level).min(LEVELS - 1);
        let levels: [(&Level, u32); LEVELS] = std::array::from_fn(|index| {
            let level = instance.levels[index]
                .as_ref()
                .unwrap_or(&definition.levels[index]);
            (level, instance.starts[index].unwrap_or(level.start))
        });
        let counter = if instance.restarts() {
            Counter::Instance(id)
        } else {
            Counter::Abstract(instance.abstract_id)
        };
        let values = self.values.entry(counter).or_default();
        values[level] =
            Some(values[level].map_or(levels[level].1, |value| value.saturating_add(1)));
        for deeper in level + 1..LEVELS {
            if !levels[deeper].0.keeps_counting {
                values[deeper] = None;
            }
        }
        let (current, _) = levels[level];
        if current.format == NumberFormat::Bullet {
            return Some(Marker::Bullet);
        }
        let mut label = String::new();
        let mut chars = current.text.chars();
        while let Some(ch) = chars.next() {
            let referenced = (ch == '%')
                .then(|| chars.clone().next()?.to_digit(10))
                .flatten()
                .filter(|digit| (1..=9).contains(digit));
            let Some(digit) = referenced else {
                label.push(ch);
                continue;
            };
            chars.next();
            let index = digit as usize - 1;
            let (referenced, start) = levels[index];
            let format = if current.legal {
                NumberFormat::Decimal
            } else {
                referenced.format
            };
            label.push_str(&format.format(values[index].unwrap_or(start)));
        }
        let label: String = label.trim().chars().take(MAX_LEVEL_TEXT).collect();
        (!label.is_empty()).then_some(Marker::Number(label))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_formats_match_word() {
        assert_eq!(NumberFormat::LowerLetter.format(28), "bb");
        assert_eq!(NumberFormat::UpperRoman.format(1994), "MCMXCIV");
        assert_eq!(NumberFormat::LowerRoman.format(4), "iv");
        assert_eq!(NumberFormat::Ordinal.format(12), "12th");
        assert_eq!(NumberFormat::Ordinal.format(22), "22nd");
        assert_eq!(NumberFormat::Chicago.format(6), "††");
        assert_eq!(NumberFormat::DecimalZero.format(7), "07");
        assert_eq!(
            NumberFormat::UpperLetter.format(u32::MAX),
            u32::MAX.to_string()
        );
    }

    #[test]
    fn counters_follow_levels_overrides_and_shared_definitions() {
        let xml = r#"<w:numbering xmlns:w="w">
            <w:abstractNum w:abstractNumId="0">
                <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
                <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="(%2)"/></w:lvl>
                <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2.%3"/><w:isLgl/></w:lvl>
            </w:abstractNum>
            <w:abstractNum w:abstractNumId="1">
                <w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="&#xF0B7;"/></w:lvl>
            </w:abstractNum>
            <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
            <w:num w:numId="2"><w:abstractNumId w:val="0"/></w:num>
            <w:num w:numId="3"><w:abstractNumId w:val="0"/>
                <w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>
            <w:num w:numId="4"><w:abstractNumId w:val="1"/></w:num>
        </w:numbering>"#;
        let numbering = Numbering::parse(xml, &Styles::default()).unwrap();
        let mut counters = Counters::new(&numbering);
        let mut next = |id, level| match counters.next(id, level) {
            Some(Marker::Number(label)) => label,
            Some(Marker::Bullet) => "bullet".to_owned(),
            None => "none".to_owned(),
        };
        assert_eq!(next(1, 0), "1.");
        assert_eq!(next(1, 1), "(a)");
        assert_eq!(next(1, 1), "(b)");
        assert_eq!(next(1, 2), "1.2.1");
        assert_eq!(next(2, 0), "2.");
        assert_eq!(next(1, 1), "(a)");
        assert_eq!(next(3, 0), "5.");
        assert_eq!(next(3, 0), "6.");
        assert_eq!(next(1, 0), "3.");
        assert_eq!(next(4, 0), "bullet");
        assert_eq!(next(9, 0), "none");
    }
}
