use pdf_oxide::PdfDocument;

use crate::Ocr;

/// Whether a page without text needs OCR: it does when its images cover a tenth of the page
/// or more, as a scan does. Smaller images, such as a logo or a rule, are not text to read.
pub(super) fn ocr(document: &PdfDocument, index: usize) -> Ocr {
    let Ok(images) = document.page_image_handles(index) else {
        return Ocr::NotNeeded;
    };
    let covered: f32 = images
        .iter()
        .map(|image| (image.bbox.width * image.bbox.height).abs())
        .sum();
    let page = document
        .get_page_media_box(index)
        .map_or(0.0, |(left, bottom, right, top)| {
            ((right - left) * (top - bottom)).abs()
        });
    if covered > 0.0 && covered >= page / 10.0 {
        Ocr::Needed
    } else {
        Ocr::NotNeeded
    }
}
