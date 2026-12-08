use quick_xml::events::BytesStart;

use super::{Field, Paragraph, Parser};
use crate::ExtractError;
use crate::formats::docx::fields::{hyperlink_target, is_page_number};
use crate::formats::docx::xml::{is_on, scan};
use crate::formats::ooxml::attr;
use crate::formats::rtf::fields::is_safe_url;
use crate::render::Emphasis;

/// The most relationship target text, such as link URLs, copied into one document's output.
const MAX_TARGET_BYTES: usize = 32 << 20;

impl Parser<'_, '_> {
    pub(super) fn visible(&self, paragraph: &Paragraph) -> bool {
        self.instructions == 0 && !paragraph.run.hidden()
    }

    pub(super) fn link_span(&self, paragraph: &mut Paragraph, target: Option<&str>) -> Field {
        if self.start_link(paragraph, target) {
            Field::Linked
        } else {
            Field::Shown
        }
    }

    pub(super) fn close(&mut self, paragraph: &mut Paragraph, field: Option<&Field>) {
        match field {
            Some(Field::Instruction(_) | Field::Hidden) => self.instructions -= 1,
            Some(Field::Linked) => paragraph.text.end_link(),
            Some(Field::Shown) | None => {}
        }
    }

    fn start_link(&self, paragraph: &mut Paragraph, target: Option<&str>) -> bool {
        let Some(target) = target.map(str::trim).filter(|target| is_safe_url(target)) else {
            return false;
        };
        if self.instructions > 0 {
            return false;
        }
        paragraph.text.start_link(target);
        paragraph.raw = true;
        true
    }

    pub(super) fn cite(
        &mut self,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
        endnote: bool,
    ) {
        let (Some(notes), Some(id)) = (&mut self.notes, attr(element, "id")) else {
            return;
        };
        let set = if endnote {
            &mut notes.endnotes
        } else {
            &mut notes.footnotes
        };
        let Some((label, definition)) = set.cite(&id) else {
            return;
        };
        paragraph.text.raw(&format!("[^{label}]"));
        paragraph.raw = true;
        if let Some(definition) = definition {
            if endnote {
                self.endnotes.push(definition);
            } else {
                self.deferred.push(definition);
            }
        }
    }

    pub(super) fn field_char(
        &mut self,
        paragraph: &mut Paragraph,
        element: &BytesStart<'_>,
        checkbox: Option<bool>,
    ) {
        match attr(element, "fldCharType").as_deref() {
            Some("begin") => {
                if let Some(checked) = checkbox
                    && self.visible(paragraph)
                {
                    paragraph.push(if checked { "☒" } else { "☐" });
                }
                self.fields.push(Field::Instruction(String::new()));
                self.instructions += 1;
            }
            Some("separate") => match self.fields.pop() {
                Some(Field::Instruction(instruction)) => {
                    let field = if is_page_number(&instruction) {
                        Field::Hidden
                    } else {
                        self.instructions -= 1;
                        self.link_span(paragraph, hyperlink_target(&instruction).as_deref())
                    };
                    self.fields.push(field);
                }
                field => self.fields.extend(field),
            },
            Some("end") => {
                let field = self.fields.pop();
                self.close(paragraph, field.as_ref());
            }
            _ => {}
        }
    }

    /// Reads the form field data inside a `fldChar` just opened, returning a checkbox's state.
    pub(super) fn form_checkbox(&mut self) -> Result<Option<bool>, ExtractError> {
        let (mut checkbox, mut default, mut checked) = (false, false, None);
        scan(self, "fldChar", |_, element, _| {
            match element.local_name().as_ref() {
                "checkBox" => checkbox = true,
                "default" if checkbox => default = is_on(&element),
                "checked" => checked = Some(is_on(&element)),
                _ => {}
            }
            Ok(())
        })?;
        Ok(checkbox.then(|| checked.unwrap_or(default)))
    }

    pub(super) fn drawing(&mut self, paragraph: &mut Paragraph) -> Result<(), ExtractError> {
        let (mut description, mut decorative, mut picture) = (String::new(), false, false);
        scan(self, "drawing", |parser, element, open| {
            match element.local_name().as_ref() {
                "txbxContent" if open => parser.nested(&mut paragraph.floating, "txbxContent")?,
                "Fallback" if open => parser.skip(&element)?,
                "docPr" => {
                    description = attr(&element, "descr")
                        .filter(|text| !text.trim().is_empty())
                        .or_else(|| attr(&element, "title"))
                        .unwrap_or_default()
                        .into_owned();
                }
                "decorative" => decorative = is_on(&element),
                "blip" | "chart" | "relIds" => picture = true,
                _ => {}
            }
            Ok(())
        })?;
        if picture && !decorative {
            self.image(paragraph, &description);
        }
        Ok(())
    }

    /// Reads legacy VML content, such as `w:pict`, through the end tag named `end`.
    pub(super) fn vml(&mut self, paragraph: &mut Paragraph, end: &str) -> Result<(), ExtractError> {
        let (mut description, mut picture) = (String::new(), false);
        scan(self, end, |parser, element, open| {
            match element.local_name().as_ref() {
                "txbxContent" if open => parser.nested(&mut paragraph.floating, "txbxContent")?,
                "shape" | "rect" => {
                    if let Some(alt) = attr(&element, "alt").filter(|alt| !alt.trim().is_empty()) {
                        description = alt.into_owned();
                    }
                }
                "imagedata" => {
                    if description.is_empty()
                        && let Some(title) = attr(&element, "title")
                    {
                        description = title.into_owned();
                    }
                    picture = true;
                }
                _ => {}
            }
            Ok(())
        })?;
        if picture {
            self.image(paragraph, &description);
        }
        Ok(())
    }

    /// Writes an image as its alternative text, since the Markdown carries no image files;
    /// images without any are left out.
    fn image(&self, paragraph: &mut Paragraph, description: &str) {
        if self.visible(paragraph) && !description.trim().is_empty() {
            for text in [" ", description, " "] {
                paragraph.text.text(text, Emphasis::default());
            }
            paragraph.raw = true;
        }
    }

    /// Charges a relationship target against the budget that stops a file from citing one
    /// long target many times to inflate its output.
    pub(super) fn copy_target(&mut self, target: Option<&str>) -> Result<(), ExtractError> {
        self.target_bytes += target.map_or(0, str::len);
        if self.target_bytes > MAX_TARGET_BYTES {
            return Err(ExtractError::TooLarge);
        }
        Ok(())
    }
}
