use pdf_oxide::PdfDocument;

use super::page::Span;
use crate::Ocr;

/// The share of the page height at the top and at the bottom where a scan's running header,
/// footer or page number sits.
const MARGIN: f32 = 0.12;
/// Characters of margin text a scanned page may carry, enough for a header and a page number.
const MAX_MARGIN_CHARS: usize = 64;
/// The share of the page one image covers on a scanned page that has margin text.
const SCAN_COVER: f32 = 0.65;

/// Whether a page needs OCR to be read. A page without text does when its images cover a tenth
/// of the page or more; smaller images, such as a logo or a rule, are not text to read. A page
/// whose only text is a short header, footer or page number in its top or bottom margin does
/// when one image covers most of the page, as a scan with a stamped page number does.
pub(super) fn ocr(document: &PdfDocument, index: usize, spans: &[Span]) -> Ocr {
    let media = document.get_page_media_box(index).ok();
    let needed = if spans.is_empty() {
        let page = media.map_or(0.0, |(left, bottom, right, top)| {
            ((right - left) * (top - bottom)).abs()
        });
        images_cover_a_tenth(document, index, page)
    } else {
        media.is_some_and(|(left, bottom, right, top)| {
            only_margin_text(spans, bottom, top)
                && one_image_covers_most(document, index, [left, bottom, right, top])
        })
    };
    if needed { Ocr::Needed } else { Ocr::NotNeeded }
}

fn images_cover_a_tenth(document: &PdfDocument, index: usize, page: f32) -> bool {
    let Ok(images) = document.page_image_handles(index) else {
        return false;
    };
    let covered: f32 = images
        .iter()
        .map(|image| (image.bbox.width * image.bbox.height).abs())
        .sum();
    covered > 0.0 && covered >= page / 10.0
}

fn only_margin_text(spans: &[Span], bottom: f32, top: f32) -> bool {
    let margin = (top - bottom) * MARGIN;
    margin > 0.0
        && spans
            .iter()
            .all(|span| span.y <= bottom + margin || span.y >= top - margin)
        && spans
            .iter()
            .flat_map(|span| span.text.chars())
            .take(MAX_MARGIN_CHARS + 1)
            .count()
            <= MAX_MARGIN_CHARS
}

fn one_image_covers_most(
    document: &PdfDocument,
    index: usize,
    [left, bottom, right, top]: [f32; 4],
) -> bool {
    let page = (right - left) * (top - bottom);
    document.page_image_handles(index).is_ok_and(|images| {
        images.iter().any(|image| {
            let rect = image.bbox;
            let width = (rect.x + rect.width).min(right) - rect.x.max(left);
            let height = (rect.y + rect.height).min(top) - rect.y.max(bottom);
            page > 0.0 && width.max(0.0) * height.max(0.0) >= page * SCAN_COVER
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, y: f32) -> Span {
        Span {
            text: text.to_owned(),
            x: 72.0,
            y,
            width: 20.0,
            font_size: 10.0,
            bold: false,
        }
    }

    #[test]
    fn margin_text_is_short_and_sits_at_the_top_or_bottom() {
        let footer = [span("Page 3", 30.0), span("ACME scan", 770.0)];
        assert!(only_margin_text(&footer, 0.0, 792.0));
        assert!(!only_margin_text(&[span("Body", 400.0)], 0.0, 792.0));
        let long = "x".repeat(65);
        assert!(!only_margin_text(&[span(&long, 30.0)], 0.0, 792.0));
        assert!(!only_margin_text(&footer, 0.0, 0.0));
    }
}
