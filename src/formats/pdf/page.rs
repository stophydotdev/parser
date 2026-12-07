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
    pub bold: bool,
}

/// The page's text spans in reading order.
pub(super) fn spans(document: &PdfDocument, index: usize) -> Result<Vec<Span>> {
    Ok(document
        .extract_spans_with_reading_order(index, ReadingOrder::ColumnAware)?
        .into_iter()
        .map(|span| Span {
            bold: bold(&span.font_name, span.font_weight.is_bold()),
            text: span.text,
            x: span.bbox.x,
            y: span.bbox.y,
            width: span.bbox.width,
            font_size: span.font_size.abs(),
        })
        .collect())
}

/// Font names are more reliable than the declared weight, which some
/// regular fonts report as bold.
fn bold(font_name: &str, declared: bool) -> bool {
    let name = font_name.to_ascii_lowercase();
    let named = |markers: &[&str]| markers.iter().any(|marker| name.contains(marker));
    named(&["bold", "black", "heavy", "demi", "cmbx"])
        || declared && !named(&["regu", "roma", "book", "light", "normal", "medium", "thin"])
}

#[cfg(test)]
mod tests {
    use super::bold;

    #[test]
    fn reads_weight_from_font_names_before_declared_weight() {
        assert!(bold("ABCDEF+Calibri-Bold", false));
        assert!(bold("CMBX12", false));
        assert!(bold("NimbusRomNo9L-Medi", true));
        assert!(!bold("URWPalladioL-Roma", true));
        assert!(!bold("Inter-Medium", true));
        assert!(!bold("Calibri", false));
    }
}
