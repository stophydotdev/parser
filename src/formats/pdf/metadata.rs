use pdf_oxide::PdfDocument;
use pdf_oxide::extractors::xmp::XmpExtractor;
use pdf_oxide::optional_content::decode_pdf_text_string;

use crate::formats::title;

/// The share of a page that images must cover for a page without text to need OCR.
const MIN_IMAGE_COVER: f32 = 0.25;

/// The document's `/Title`, from its information dictionary or else its XMP metadata.
pub(super) fn title(document: &PdfDocument) -> Option<String> {
    info_title(document)
        .and_then(|text| title::clean(&text))
        .or_else(|| {
            let xmp = XmpExtractor::extract(document).ok()??;
            title::clean(&xmp.dc_title?)
        })
}

fn info_title(document: &PdfDocument) -> Option<String> {
    let info = document
        .resolve_object(document.trailer().as_dict()?.get("Info")?)
        .ok()?;
    let title = document
        .resolve_object(info.as_dict()?.get("Title")?)
        .ok()?;
    Some(decode_pdf_text_string(title.as_string()?))
}

/// Whether the images a page draws cover at least [`MIN_IMAGE_COVER`] of its visible area.
pub(super) fn covered_by_images(document: &PdfDocument, index: usize) -> bool {
    let Ok((x0, y0, x1, y1)) = document.get_page_visible_box(index) else {
        return false;
    };
    let (left, right, bottom, top) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
    let page = (right - left) * (top - bottom);
    let Ok(images) = document.page_image_handles(index) else {
        return false;
    };
    let covered: f32 = images
        .iter()
        .map(|image| {
            let bbox = image.bbox;
            let width = (bbox.x + bbox.width).min(right) - bbox.x.max(left);
            let height = (bbox.y + bbox.height).min(top) - bbox.y.max(bottom);
            width.max(0.0) * height.max(0.0)
        })
        .sum();
    page > 0.0 && covered >= MIN_IMAGE_COVER * page
}
