use std::borrow::Cow;

use quick_xml::events::BytesStart;

use super::{Kind, Paragraph, Parser, Stream};
use crate::ExtractError;
use crate::formats::docx::body::Field;
use crate::formats::docx::fields::{hyperlink_target, is_page_number};
use crate::formats::docx::styles::{RunProperties, read_run_properties};
use crate::formats::docx::xml::read_text;
use crate::formats::docx::{links, math};
use crate::formats::ooxml::attr;

const MAX_INSTRUCTION: usize = 4096;

impl Parser<'_, '_> {
    pub(super) fn paragraph_start(
        &mut self,
        out: &mut Stream,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
    ) -> Result<(), ExtractError> {
        match element.local_name().as_ref() {
            "r" => paragraph.run = paragraph.base,
            "rPr" => {
                let mut direct = RunProperties::default();
                let style = read_run_properties(&mut self.reader, &mut direct)?;
                let character = style
                    .and_then(|style| self.part.styles.get(&style))
                    .map_or_else(RunProperties::default, |style| style.run);
                paragraph.run = direct.or(character).or(paragraph.base);
            }
            "t" => {
                let text = read_text(&mut self.reader)?;
                if self.visible(paragraph) {
                    if out.top && matches!(paragraph.kind, Kind::Body) {
                        *self.sizes.entry(paragraph.run.size()).or_default() += text.len();
                    }
                    paragraph.push(&text);
                }
            }
            "instrText" => {
                let text = read_text(&mut self.reader)?;
                if let Some(Field::Instruction(instruction)) = self.fields.last_mut()
                    && instruction.len() < MAX_INSTRUCTION
                {
                    instruction.push_str(&text);
                }
            }
            "hyperlink" => {
                let target = attr(element, "id")
                    .and_then(|id| self.part.relationships.external(&id).map(str::to_owned))
                    .or_else(|| attr(element, "anchor").map(|name| links::internal(&name)));
                self.copy_target(target.as_deref())?;
                let span = self.link_span(paragraph, target.as_deref());
                paragraph.spans.push(span);
            }
            "fldSimple" => {
                let instruction = attr(element, "instr").unwrap_or_default();
                let span = if is_page_number(&instruction) {
                    self.instructions += 1;
                    Field::Hidden
                } else {
                    self.link_span(paragraph, hyperlink_target(&instruction).as_deref())
                };
                paragraph.spans.push(span);
            }
            "fldChar" => {
                let checkbox = self.form_checkbox()?;
                self.field_char(paragraph, element, checkbox);
            }
            "drawing" => self.drawing(paragraph)?,
            name @ ("oMathPara" | "oMath") => {
                let delimiter = if name == "oMathPara" { "$$" } else { "$" };
                let latex = math::latex(&mut self.reader, name)?;
                if self.visible(paragraph) && !latex.is_empty() {
                    paragraph
                        .text
                        .raw(&format!("{delimiter}{latex}{delimiter}"));
                    paragraph.raw = true;
                }
            }
            "pict" | "object" => self.vml(paragraph, element.local_name().as_ref())?,
            "AlternateContent" | "Choice" | "Fallback" => {
                self.alternate(&mut paragraph.alternates, element)?;
            }
            "pPr" | "del" | "moveFrom" | "delText" | "delInstrText" | "sdtPr" | "sdtEndPr"
            | "customXmlPr" | "rPrChange" => self.skip(element)?,
            _ => self.paragraph_empty(out, paragraph, element),
        }
        Ok(())
    }

    pub(super) fn paragraph_empty(
        &mut self,
        out: &mut Stream,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
    ) {
        let name = element.local_name();
        match name.as_ref() {
            "fldChar" => return self.field_char(paragraph, element, None),
            "bookmarkStart" => {
                paragraph.bookmarks.extend(
                    attr(element, "name")
                        .filter(|name| name != "_GoBack")
                        .map(Cow::into_owned),
                );
                return;
            }
            _ => {}
        }
        if !self.visible(paragraph) {
            return;
        }
        match name.as_ref() {
            "r" => paragraph.run = paragraph.base,
            "tab" | "ptab" => paragraph.push(" "),
            "br" => match attr(element, "type").as_deref() {
                Some("page") if out.top => {
                    self.emit_part(out, paragraph);
                    self.page_break(out);
                }
                Some("page" | "column") => paragraph.push(" "),
                _ => paragraph.text.line_break(),
            },
            "cr" => paragraph.text.line_break(),
            "noBreakHyphen" => paragraph.push("-"),
            "sym" => {
                let code =
                    attr(element, "char").and_then(|code| u32::from_str_radix(&code, 16).ok());
                let font = attr(element, "font").unwrap_or_default();
                if let Some(ch) = code.and_then(|code| symbol(&font, code)) {
                    paragraph.push(ch.encode_utf8(&mut [0; 4]));
                }
            }
            "footnoteReference" => self.cite(paragraph, element, false),
            "endnoteReference" => self.cite(paragraph, element, true),
            _ => {}
        }
    }
}

fn symbol(font: &str, code: u32) -> Option<char> {
    let code = if (0xF000..=0xF0FF).contains(&code) {
        code - 0xF000
    } else {
        code
    };
    let font = font.to_ascii_lowercase();
    let mapped = match (font.as_str(), code) {
        ("symbol", 0xB7) | ("wingdings", 0x9F) => '•',
        ("symbol", 0xB4) => '×',
        ("symbol", 0xB0) => '°',
        ("symbol", 0xB1) => '±',
        ("symbol", 0xA3) => '≤',
        ("symbol", 0xB3) => '≥',
        ("symbol", 0xB9) => '≠',
        ("symbol", 0xAE) => '→',
        ("symbol", 0xAC) => '←',
        ("symbol", 0xD3 | 0xE3) => '©',
        ("symbol", 0xD2 | 0xE2) => '®',
        ("symbol", 0xD4 | 0xE4) => '™',
        ("symbol", 0x61..=0x7A) => {
            return "αβχδεφγηιϕκλμνοπθρστυϖωξψζ"
                .chars()
                .nth((code - 0x61) as usize);
        }
        ("symbol", 0x41..=0x5A) => {
            return "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ"
                .chars()
                .nth((code - 0x41) as usize);
        }
        ("wingdings", 0xFC) | ("wingdings 2", 0x50) => '✓',
        ("wingdings", 0xFB) | ("wingdings 2", 0x4F) => '✗',
        ("wingdings", 0xFE) | ("wingdings 2", 0x52) => '☑',
        ("wingdings", 0xFD) | ("wingdings 2", 0x54) => '☒',
        ("wingdings", 0x6F | 0xA8) | ("wingdings 2", 0xA3) => '☐',
        ("wingdings", 0x71) => '❑',
        ("wingdings", 0x6E) => '■',
        ("wingdings", 0xA7) => '▪',
        ("wingdings", 0x76) => '❖',
        ("wingdings", 0xD8) => '➢',
        ("wingdings", 0xE0 | 0xE8) => '➔',
        ("symbol" | "wingdings" | "wingdings 2" | "wingdings 3" | "webdings", _) => return None,
        _ => return char::from_u32(code).filter(|ch| !ch.is_control()),
    };
    Some(mapped)
}
