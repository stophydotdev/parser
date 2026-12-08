mod inline;

use quick_xml::events::Event;

use super::{Kind, Paragraph, Parser, Stream};
use crate::ExtractError;
use crate::formats::docx::numbering::Marker;
use crate::formats::docx::pages::Mark;
use crate::formats::docx::styles::{
    ParagraphProperties, RunProperties, Style, read_paragraph_properties,
};
use crate::formats::ooxml::{escape, item};
use crate::model::Block;
use crate::render::Inline;

impl Parser<'_, '_> {
    pub(super) fn paragraph(&mut self, out: &mut Stream) -> Result<(), ExtractError> {
        let mut properties = ParagraphProperties::default();
        let mut event = self.next()?;
        while matches!(event, Event::Text(_) | Event::Comment(_)) {
            event = self.next()?;
        }
        if let Event::Start(element) | Event::Empty(element) = &event
            && element.local_name().as_ref() == "pPr"
        {
            if matches!(event, Event::Start(_)) {
                read_paragraph_properties(&mut self.reader, &mut properties)?;
            }
            event = self.next()?;
        }
        let styles = self.part.styles;
        let style = styles.paragraph(properties.style.as_deref());
        if let Some(style) = style {
            properties = properties.or(&style.paragraph);
        }
        let base = style
            .map_or_else(RunProperties::default, |style| style.run)
            .or(styles.defaults());
        let mut paragraph = Paragraph {
            kind: self.classify(&properties, style, out),
            text: Inline::default(),
            plain: String::new(),
            size: 0,
            raw: false,
            in_field: !self.fields.is_empty(),
            base,
            run: base,
            spans: Vec::new(),
            alternates: Vec::new(),
            floating: Stream::nested(),
            bookmarks: Vec::new(),
        };
        loop {
            match event {
                Event::Start(element) => self.paragraph_start(out, &mut paragraph, &element)?,
                Event::Empty(element) => self.paragraph_empty(out, &mut paragraph, &element),
                Event::End(element) => match element.local_name().as_ref() {
                    "p" => break,
                    "hyperlink" | "fldSimple" => {
                        let span = paragraph.spans.pop();
                        self.close(&mut paragraph, span.as_ref());
                    }
                    "AlternateContent" => drop(paragraph.alternates.pop()),
                    _ => {}
                },
                Event::Eof => return Err(ExtractError::InvalidDocx),
                _ => {}
            }
            event = self.next()?;
        }
        self.emit_part(out, &mut paragraph);
        for mark in paragraph.floating.marks {
            self.emit(out, mark);
        }
        if let Some(section) = properties.section {
            self.section(section);
            if out.top {
                out.marks.push(Mark::SectionEnd(self.sections.len() - 1));
            }
        }
        Ok(())
    }

    fn classify(
        &mut self,
        properties: &ParagraphProperties,
        style: Option<&Style>,
        out: &mut Stream,
    ) -> Kind {
        if properties.page_break_before == Some(true) && out.page_has_content() {
            self.page_break(out);
        }
        let level = properties.level.unwrap_or(0);
        let marker = properties
            .numbering
            .filter(|id| *id != 0)
            .and_then(|id| self.counters.next(id, level));
        if let Some(depth) = style.and_then(|style| style.toc) {
            return Kind::Item { depth, label: None };
        }
        if style.is_some_and(|style| style.title) {
            self.title = true;
            return Kind::Heading {
                level: 0,
                label: None,
            };
        }
        if let Some(outline) = properties.outline.filter(|outline| *outline < 9) {
            let label = match marker {
                Some(Marker::Number(label)) => Some(label),
                _ => None,
            };
            return Kind::Heading {
                level: (outline + 1).min(6),
                label,
            };
        }
        match marker {
            Some(Marker::Bullet) => Kind::Item {
                depth: level,
                label: None,
            },
            Some(Marker::Number(label)) => Kind::Item {
                depth: level,
                label: Some(label),
            },
            None => Kind::Body,
        }
    }

    /// Emits the paragraph text read so far; a page break can split one paragraph into parts.
    fn emit_part(&mut self, out: &mut Stream, paragraph: &mut Paragraph) {
        let text = std::mem::take(&mut paragraph.text).finish();
        let plain = std::mem::take(&mut paragraph.plain);
        let size = std::mem::take(&mut paragraph.size);
        let raw = std::mem::take(&mut paragraph.raw);
        if text.is_empty() {
            return;
        }
        let mark = match std::mem::replace(&mut paragraph.kind, Kind::Body) {
            Kind::Heading { level, label } => {
                self.heading_sizes.entry(level).or_insert(size);
                Mark::Block(Block::Heading {
                    level,
                    text: match label {
                        Some(label) => format!("{label} {text}"),
                        None => text,
                    },
                })
            }
            Kind::Item { depth, label } => Mark::Item(item(depth, label, text)),
            Kind::Body
                if out.top
                    && !raw
                    && !paragraph.in_field
                    && self.fields.is_empty()
                    && is_heading_like(&plain) =>
            {
                Mark::Candidate {
                    size,
                    heading: escape(&plain),
                    paragraph: text,
                }
            }
            Kind::Body => Mark::Block(Block::Paragraph(text)),
        };
        let bookmarks = std::mem::take(&mut paragraph.bookmarks);
        if out.top
            && matches!(
                mark,
                Mark::Block(Block::Heading { .. }) | Mark::Candidate { .. }
            )
        {
            let index = out.marks.len();
            self.bookmarks
                .extend(bookmarks.into_iter().map(|name| (name, index)));
        }
        self.emit(out, mark);
    }
}

fn is_heading_like(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() <= 100
        && text.chars().any(char::is_alphabetic)
        && !text.starts_with(['☐', '☒', '☑'])
        && !text.ends_with(['.', ',', ';', ':', '!', '。', '，', '；', '：', '！'])
}
