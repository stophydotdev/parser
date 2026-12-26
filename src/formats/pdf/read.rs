use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use pdf_oxide::{Error, PdfDocument};
use rayon::prelude::*;

use super::contain::contained;
use super::headings::Styles;
use super::lines::{self, TextLine};
use super::replacement::Replacements;
use super::tables::{self, Table};
use super::tags::Tags;
use super::{counted, info, open_error, page, scan, tree};
use crate::stop::{self, Stop};
use crate::{Metadata, Ocr, ParseError};

/// Documents open at once, however many threads there are. Each holds the whole file, its object
/// table and the fonts and objects of the pages it read.
const COPIES: usize = 2;
/// Pages read before a document is opened afresh, which frees what it kept of them.
const PAGES_PER_COPY: usize = 64;
/// Files past this size are read by one document alone, to spare the memory of a second.
const SHARED_BYTES: usize = 2 << 20;
/// Pages that may panic before the rest are given up, as each costs a new document.
const MAX_PANICS: usize = 32;

/// What a page's Markdown is written from.
pub(super) struct Content {
    pub number: usize,
    pub lines: Vec<TextLine>,
    pub styles: Styles,
    pub tables: Vec<Table>,
    pub bounds: Option<(f32, f32)>,
    pub ocr: Ocr,
}

pub(super) struct Reader<'a> {
    pdf: &'a [u8],
    tags: Tags,
    replacements: Replacements,
    damaged: bool,
    places: Vec<Option<usize>>,
    /// The document already open. Its lock is held while another opens, which takes the memory
    /// of the file twice for a moment.
    first: Mutex<Option<PdfDocument>>,
    panics: AtomicUsize,
    stop: Option<Stop>,
    pub total_pages: usize,
    pub metadata: Metadata,
}

impl<'a> Reader<'a> {
    pub(super) fn new(pdf: &'a [u8], stop: Option<Stop>) -> Result<Self, ParseError> {
        contained(move || {
            let tags = Tags::find(pdf);
            let document = open(pdf, &tags)?;
            let damaged = !tree::is_whole(&document);
            if damaged {
                tree::recover(&document);
            }
            let total_pages = counted(&document)?;
            let places = if damaged {
                tree::places(&document, total_pages)
            } else {
                Vec::new()
            };
            let metadata = info::metadata(&document);
            let reopen = || {
                let document = open(pdf, &tags)?;
                if damaged {
                    tree::recover(&document);
                }
                Ok(document)
            };
            let (replacements, document) = Replacements::read(document, &tags.holders, reopen)?;
            Ok(Self {
                pdf,
                tags,
                replacements,
                damaged,
                places,
                first: Mutex::new(Some(document)),
                panics: AtomicUsize::new(0),
                stop,
                total_pages,
                metadata,
            })
        })
    }

    /// Reads the pages in order. A page that cannot be read leaves its error in its place.
    pub(super) fn pages(&self, numbers: &[usize]) -> Vec<Result<Content, ParseError>> {
        let whole = self.damaged || self.tags.kept;
        let large = self.pdf.len() > SHARED_BYTES;
        let copies = if whole || large { 1 } else { COPIES };
        let length = if whole {
            numbers.len()
        } else {
            numbers.len().div_ceil(copies).min(PAGES_PER_COPY)
        };
        let batches: Vec<&[usize]> = numbers.chunks(length.max(1)).collect();
        if let [batch] = batches[..] {
            return self.batch(batch);
        }
        let next = AtomicUsize::new(0);
        let read: Vec<Vec<(usize, Vec<_>)>> = (0..copies)
            .into_par_iter()
            .with_max_len(1)
            .map(|_| {
                let take = || next.fetch_add(1, Ordering::Relaxed);
                std::iter::repeat_with(take)
                    .map_while(|index| Some((index, self.batch(batches.get(index)?))))
                    .collect()
            })
            .collect();
        let mut read: Vec<_> = read.into_iter().flatten().collect();
        read.sort_unstable_by_key(|&(index, _)| index);
        read.into_iter().flat_map(|(_, pages)| pages).collect()
    }

    /// Whether pdf_oxide panicked on a page or could not open the file again.
    pub(super) fn panicked(&self) -> bool {
        self.panics.load(Ordering::Relaxed) > 0
    }

    fn batch(&self, numbers: &[usize]) -> Vec<Result<Content, ParseError>> {
        let mut pages = Vec::with_capacity(numbers.len());
        while pages.len() < numbers.len() {
            let done = pages.len();
            let mut opened = false;
            let read = contained(|| {
                let document = self.document()?;
                opened = true;
                for &number in &numbers[done..] {
                    pages.push(self.page(&document, number));
                }
                Ok(())
            });
            if read.is_ok() {
                break;
            }
            let failed = |&number| Err(ParseError::PageFailed { page: number });
            let panics = self.panics.fetch_add(1, Ordering::Relaxed);
            let lost = if opened && panics < MAX_PANICS {
                pages.len() + 1
            } else {
                numbers.len()
            };
            pages.extend(numbers[pages.len()..lost].iter().map(failed));
        }
        pages
    }

    fn document(&self) -> Result<PdfDocument, ParseError> {
        let mut first = self.first.lock().map_err(|_| ParseError::InvalidPdf)?;
        if let Some(document) = first.take() {
            return Ok(document);
        }
        let document = open(self.pdf, &self.tags)?;
        if self.damaged {
            tree::recover(&document);
        }
        Ok(document)
    }

    fn page(&self, document: &PdfDocument, number: usize) -> Result<Content, ParseError> {
        stop::check(self.stop.as_ref())?;
        let failed = |error: Error| match error {
            Error::EncryptedPdf => ParseError::Protected,
            _ => ParseError::PageFailed { page: number },
        };
        let place = self.places.get(number - 1);
        let index = place
            .copied()
            .unwrap_or(Some(number - 1))
            .ok_or(ParseError::PageFailed { page: number })?;
        let spans = page::spans(document, index, &self.replacements).map_err(failed)?;
        let ocr = scan::ocr(document, index, &spans);
        let drawing = tables::drawing(document, index).map_err(failed)?;
        let bounds = document
            .get_page_media_box(index)
            .ok()
            .map(|(_, bottom, _, top)| (bottom, top));
        let lines = lines::lines(spans);
        let tables = tables::detect(&lines, &drawing);
        let mut styles = Styles::new(&lines);
        let lines: Vec<TextLine> = lines.into_iter().map(TextLine::from).collect();
        styles.add_sizes(&lines);
        Ok(Content {
            number,
            tables,
            lines,
            styles,
            bounds,
            ocr,
        })
    }
}

/// Every thread reading pages opens its own copy, because pdf_oxide returns different text
/// from run to run when threads share one document.
pub(super) fn open(pdf: &[u8], tags: &Tags) -> Result<PdfDocument, ParseError> {
    let mut copy = pdf.to_vec();
    tags.hide(&mut copy);
    let mut document = PdfDocument::from_bytes(copy).map_err(|error| open_error(&error))?;
    document.source_bytes = Vec::new();
    if document.is_encrypted()
        && (!matches!(document.authenticate(b""), Ok(true))
            || document
                .permissions()
                .is_some_and(|permissions| !permissions.copy))
    {
        return Err(ParseError::Protected);
    }
    Ok(document)
}
