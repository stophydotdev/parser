use pdf_oxide::document::ReadingOrder;
use pdf_oxide::{PdfDocument, Result};

/// A run of text with one font, in PDF user space.
#[derive(Clone, Debug)]
pub(super) struct Span {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub font_size: f32,
}

/// The page's text spans in reading order.
pub(super) fn spans(document: &PdfDocument, index: usize) -> Result<Vec<Span>> {
    Ok(document
        .extract_spans_with_reading_order(index, ReadingOrder::ColumnAware)?
        .into_iter()
        .map(|span| Span {
            text: span.text,
            x: span.bbox.x,
            y: span.bbox.y,
            width: span.bbox.width,
            font_size: span.font_size.abs(),
        })
        .collect())
}
