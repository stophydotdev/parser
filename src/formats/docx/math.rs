use std::borrow::Cow;

use quick_xml::events::Event;

use super::latex::{FUNCTIONS, delimiter, push_symbol};
use super::xml::{XmlReader, next, read_text, skip};
use crate::ExtractError;
use crate::formats::ooxml::attr;

/// The deepest nesting of equation structures the parser follows.
const MAX_DEPTH: usize = 32;

/// Reads Office Math just opened, through the end tag named `end`, as LaTeX.
pub(super) fn latex(reader: &mut XmlReader<'_>, end: &str) -> Result<String, ExtractError> {
    let mut latex = String::new();
    content(reader, end, &mut latex, 0)?;
    Ok(latex.trim().to_owned())
}

#[derive(Default)]
struct Parts {
    elements: Vec<String>,
    numerator: String,
    denominator: String,
    lower: String,
    upper: String,
    degree: String,
    name: String,
    character: Option<String>,
    begin: Option<String>,
    close: Option<String>,
    separator: Option<String>,
    hide_degree: bool,
    top: bool,
}

fn content(
    reader: &mut XmlReader<'_>,
    end: &str,
    latex: &mut String,
    depth: usize,
) -> Result<(), ExtractError> {
    if depth > MAX_DEPTH {
        return Err(ExtractError::TooLarge);
    }
    loop {
        match next(reader)? {
            Event::Start(element) => {
                let name = element.local_name();
                match name.as_ref() {
                    "r" => run(reader, latex)?,
                    "oMath" => {
                        if !latex.is_empty() {
                            latex.push_str(" \\\\ ");
                        }
                        content(reader, "oMath", latex, depth + 1)?;
                    }
                    structure @ ("f" | "sSub" | "sSup" | "sSubSup" | "sPre" | "nary" | "rad"
                    | "d" | "acc" | "bar" | "func" | "limLow" | "limUpp"
                    | "groupChr" | "box" | "borderBox" | "phant" | "eqArr" | "m") => {
                        let structure = structure.to_owned();
                        let parts = read_parts(reader, &structure, depth + 1)?;
                        compose(&structure, &parts, latex);
                    }
                    _ => skip(reader, &element)?,
                }
            }
            Event::End(element) if element.local_name().as_ref() == end => return Ok(()),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

fn run(reader: &mut XmlReader<'_>, latex: &mut String) -> Result<(), ExtractError> {
    loop {
        match next(reader)? {
            Event::Start(element) if element.local_name().as_ref() == "t" => {
                for ch in read_text(reader)?.chars() {
                    push_symbol(latex, ch);
                }
            }
            Event::Start(element) => skip(reader, &element)?,
            Event::End(element) if element.local_name().as_ref() == "r" => return Ok(()),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

fn read_parts(reader: &mut XmlReader<'_>, end: &str, depth: usize) -> Result<Parts, ExtractError> {
    let mut parts = Parts::default();
    loop {
        match next(reader)? {
            Event::Start(element) => {
                let name = element.local_name();
                let name = name.as_ref();
                let mut latex = String::new();
                match name {
                    "e" | "num" | "den" | "sub" | "sup" | "deg" | "fName" | "lim" => {
                        content(reader, name, &mut latex, depth + 1)?;
                    }
                    "mr" => {
                        let row = read_parts(reader, "mr", depth + 1)?;
                        parts.elements.push(row.elements.join(" & "));
                        continue;
                    }
                    name if name.ends_with("Pr") => {
                        properties(reader, name, &mut parts)?;
                        continue;
                    }
                    _ => {
                        skip(reader, &element)?;
                        continue;
                    }
                }
                match name {
                    "num" => parts.numerator = latex,
                    "den" => parts.denominator = latex,
                    "sub" | "lim" => parts.lower = latex,
                    "sup" => parts.upper = latex,
                    "deg" => parts.degree = latex,
                    "fName" => parts.name = latex,
                    _ => parts.elements.push(latex),
                }
            }
            Event::End(element) if element.local_name().as_ref() == end => return Ok(parts),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

fn properties(
    reader: &mut XmlReader<'_>,
    end: &str,
    parts: &mut Parts,
) -> Result<(), ExtractError> {
    loop {
        match next(reader)? {
            Event::Start(element) | Event::Empty(element) => {
                let value = attr(&element, "val").map(Cow::into_owned);
                match element.local_name().as_ref() {
                    "chr" => parts.character = value,
                    "begChr" => parts.begin = value,
                    "endChr" => parts.close = value,
                    "sepChr" => parts.separator = value,
                    "degHide" => parts.hide_degree = value.is_none_or(|value| value != "0"),
                    "pos" => parts.top = value.as_deref() == Some("top"),
                    _ => {}
                }
            }
            Event::End(element) if element.local_name().as_ref() == end => return Ok(()),
            Event::Eof => return Err(ExtractError::InvalidDocx),
            _ => {}
        }
    }
}

fn compose(structure: &str, parts: &Parts, latex: &mut String) {
    let element = parts.elements.first().map_or("", String::as_str);
    let scripts = |latex: &mut String| {
        if !parts.lower.is_empty() {
            latex.push_str(&format!("_{{{}}}", parts.lower));
        }
        if !parts.upper.is_empty() {
            latex.push_str(&format!("^{{{}}}", parts.upper));
        }
    };
    match structure {
        "f" => latex.push_str(&format!(
            "\\frac{{{}}}{{{}}}",
            parts.numerator, parts.denominator
        )),
        "sSub" | "sSup" | "sSubSup" | "limLow" | "limUpp" => {
            let base = if structure.starts_with("lim") && element == "lim" {
                "\\lim".to_owned()
            } else {
                format!("{{{element}}}")
            };
            latex.push_str(&base);
            if structure == "limUpp" {
                latex.push_str(&format!("^{{{}}}", parts.lower));
            } else {
                scripts(latex);
            }
        }
        "sPre" => {
            latex.push_str("{}");
            scripts(latex);
            latex.push_str(&format!("{{{element}}}"));
        }
        "nary" => {
            let operator = parts.character.as_deref().unwrap_or("∫");
            latex.push_str(match operator {
                "∑" => "\\sum",
                "∏" => "\\prod",
                "∐" => "\\coprod",
                "∬" => "\\iint",
                "∭" => "\\iiint",
                "∮" => "\\oint",
                "⋃" => "\\bigcup",
                "⋂" => "\\bigcap",
                "⋁" => "\\bigvee",
                "⋀" => "\\bigwedge",
                _ => "\\int",
            });
            scripts(latex);
            latex.push_str(&format!("{{{element}}}"));
        }
        "rad" if parts.hide_degree || parts.degree.is_empty() => {
            latex.push_str(&format!("\\sqrt{{{element}}}"));
        }
        "rad" => latex.push_str(&format!("\\sqrt[{}]{{{element}}}", parts.degree)),
        "d" => {
            let separator = parts.separator.as_deref().unwrap_or("|");
            latex.push_str(&format!(
                "\\left{}{}\\right{}",
                delimiter(parts.begin.as_deref().unwrap_or("(")),
                parts.elements.join(separator),
                delimiter(parts.close.as_deref().unwrap_or(")"))
            ));
        }
        "acc" => {
            let accent = match parts.character.as_deref().unwrap_or("\u{302}") {
                "\u{303}" | "~" => "\\tilde",
                "\u{304}" | "\u{305}" | "¯" => "\\bar",
                "\u{307}" => "\\dot",
                "\u{308}" => "\\ddot",
                "\u{20D7}" | "→" => "\\vec",
                "\u{301}" => "\\acute",
                "\u{300}" => "\\grave",
                "\u{306}" => "\\breve",
                "\u{30C}" => "\\check",
                _ => "\\hat",
            };
            latex.push_str(&format!("{accent}{{{element}}}"));
        }
        "bar" if parts.top => latex.push_str(&format!("\\overline{{{element}}}")),
        "bar" => latex.push_str(&format!("\\underline{{{element}}}")),
        "func" => {
            let name = parts.name.trim();
            if FUNCTIONS.contains(&name) {
                latex.push_str(&format!("\\{name} {element}"));
            } else {
                latex.push_str(&format!("{name} {element}"));
            }
        }
        "groupChr" if parts.top => latex.push_str(&format!("\\overbrace{{{element}}}")),
        "groupChr" => latex.push_str(&format!("\\underbrace{{{element}}}")),
        "eqArr" => latex.push_str(&format!(
            "\\begin{{aligned}}{}\\end{{aligned}}",
            parts.elements.join(" \\\\ ")
        )),
        "m" => latex.push_str(&format!(
            "\\begin{{matrix}}{}\\end{{matrix}}",
            parts.elements.join(" \\\\ ")
        )),
        _ => latex.push_str(&parts.elements.concat()),
    }
}

#[cfg(test)]
mod tests {
    use quick_xml::Reader;

    use super::*;

    fn convert(xml: &str) -> String {
        let mut reader = Reader::from_str(xml);
        loop {
            if let Event::Start(element) = next(&mut reader).unwrap()
                && element.local_name().as_ref() == "oMathPara"
            {
                return latex(&mut reader, "oMathPara").unwrap();
            }
        }
    }

    #[test]
    fn office_math_becomes_latex() {
        let r = |text: &str| format!("<m:r><w:rPr/><m:t>{text}</m:t></m:r>");
        let xml = format!(
            r#"<m:oMathPara xmlns:m="m" xmlns:w="w"><m:oMath>{}<m:d><m:e><m:acc><m:e>{}</m:e></m:acc></m:e></m:d>{}<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f><m:nary><m:naryPr><m:chr m:val="∑"/></m:naryPr><m:sub>{}</m:sub><m:sup>{}</m:sup><m:e><m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup></m:e></m:nary><m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e>{}</m:e></m:rad></m:oMath></m:oMathPara>"#,
            r("Var"),
            r("θ"),
            r("="),
            r("49"),
            r("50"),
            r("i=1"),
            r("50"),
            r("x"),
            r("2"),
            r("n &amp; {k}"),
        );
        assert_eq!(
            convert(&xml),
            "Var\\left(\\hat{\\theta }\\right)=\\frac{49}{50}\\sum_{i=1}^{50}{{x}^{2}}\\sqrt{n \\& \\{k\\}}"
        );
    }
}
