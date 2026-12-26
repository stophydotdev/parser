use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pdf_oxide::PdfDocument;
use pdf_oxide::layout::TextSpan;
use pdf_oxide::object::{Object, ObjectRef};
use pdf_oxide::optional_content::decode_pdf_text_string;
use pdf_oxide::structure::McidScope;

use super::{marked, tree};
use crate::ParseError;

/// The deepest structure element followed, up or down.
const MAX_DEPTH: usize = 64;
/// Elements followed below those with replacement text, so shared children end.
const MAX_ELEMENTS: usize = 1 << 20;

/// Elements with replacement text read before a document is opened afresh, as it keeps all the
/// objects around them.
const HOLDERS_PER_DOCUMENT: usize = 4000;

type Dictionary = HashMap<String, Object>;
type Key = (McidScope, u32);

/// A piece of page text that a structure element's `/ActualText` stands for.
struct Piece {
    element: usize,
    order: usize,
    /// Set on the first page of the element only, where the text is written.
    text: Option<Arc<str>>,
}

/// The `/ActualText` of structure elements, by the page text it replaces.
#[derive(Default)]
pub(super) struct Replacements {
    pieces: HashMap<Key, Piece>,
}

impl Replacements {
    /// Reads the text through `document`, or through others when there is much of it, and also
    /// returns the last one.
    pub(super) fn read(
        document: PdfDocument,
        holders: &[u32],
        reopen: impl Fn() -> Result<PdfDocument, ParseError>,
    ) -> Result<(Self, PdfDocument), ParseError> {
        if holders.is_empty() {
            return Ok((Self::default(), document));
        }
        let mut reader = Reader {
            pages: tree::indexes(&document),
            document,
            parents: HashMap::new(),
            left: MAX_ELEMENTS,
            elements: 0,
            found: Self::default(),
        };
        for (group, holders) in holders.chunks(HOLDERS_PER_DOCUMENT).enumerate() {
            if group > 0 {
                reader.document = reopen()?;
            }
            for &holder in holders {
                let object = ObjectRef::new(holder, 0);
                let Ok(Object::Dictionary(element)) = reader.document.load_object(object) else {
                    continue;
                };
                if let Some(above) = reader.inherited(&element, 0) {
                    reader.element(&element, above.page, None, 0);
                }
            }
        }
        Ok((reader.found, reader.document))
    }

    /// Writes each replacement text once, in place of all the text it stands for.
    ///
    /// Text with letters or digits stays when its replacement has none, as some producers tag
    /// whole words with a space. Text that its page's own content replaces stays as well.
    pub(super) fn apply(&self, document: &PdfDocument, index: usize, spans: &mut Vec<TextSpan>) {
        if self.pieces.is_empty() {
            return;
        }
        let page = McidScope::Page(u32::try_from(index).unwrap_or(u32::MAX));
        let key = |span: &TextSpan| {
            let scope = span.mcid_scope.clone().unwrap_or_else(|| page.clone());
            span.mcid.map(|mcid| (scope, mcid))
        };
        let mut elements: HashMap<usize, (usize, bool)> = HashMap::new();
        let mut scopes = HashSet::new();
        for span in spans.iter() {
            let Some(key) = key(span) else { continue };
            if let Some(piece) = self.pieces.get(&key) {
                let (_, letters) = elements.entry(piece.element).or_insert((usize::MAX, false));
                *letters |= span.text.chars().any(char::is_alphanumeric);
                scopes.insert(key.0);
            }
        }
        if elements.is_empty() {
            return;
        }
        let kept = marked::replaced(document, index, &scopes);
        for span in spans.iter() {
            let Some(key) = key(span).filter(|key| !kept.contains(&key.1)) else {
                continue;
            };
            if let Some(piece) = self.pieces.get(&key)
                && let Some((first, _)) = elements.get_mut(&piece.element)
            {
                *first = piece.order.min(*first);
            }
        }
        let mut written = HashSet::new();
        spans.retain_mut(|span| {
            let Some(key) = key(span).filter(|key| !kept.contains(&key.1)) else {
                return true;
            };
            let Some(piece) = self.pieces.get(&key) else {
                return true;
            };
            let &(first, letters) = elements.get(&piece.element).unwrap_or(&(0, false));
            match &piece.text {
                Some(text) if letters && !text.chars().any(char::is_alphanumeric) => true,
                Some(text) if piece.order == first && written.insert(piece.element) => {
                    span.text = text.to_string();
                    true
                }
                _ => false,
            }
        });
    }
}

struct Active {
    element: usize,
    text: Arc<str>,
    first_page: Option<u32>,
}

/// What an element of the tree takes from those above it.
#[derive(Clone, Copy)]
struct Above {
    page: Option<u32>,
}

struct Reader {
    document: PdfDocument,
    pages: HashMap<ObjectRef, u32>,
    /// What each element above others gives them, or nothing outside the tree.
    parents: HashMap<ObjectRef, Option<Above>>,
    left: usize,
    elements: usize,
    found: Replacements,
}

impl Reader {
    fn page(&self, element: &Dictionary) -> Option<u32> {
        let page = element.get("Pg")?.as_reference()?;
        self.pages.get(&page).copied()
    }

    /// The page an element takes from those above it, or nothing when it is not in the tree.
    fn inherited(&mut self, element: &Dictionary, depth: usize) -> Option<Above> {
        let above = element.get("P")?.as_reference()?;
        if let Some(&known) = self.parents.get(&above) {
            return known;
        }
        self.parents.insert(above, None);
        let parent = self.document.load_object(above).ok()?;
        let parent = parent.as_dict()?;
        let named = |name: &str| parent.get("Type").and_then(Object::as_name) == Some(name);
        let known = if named("StructTreeRoot") {
            Some(Above { page: None })
        } else if depth < MAX_DEPTH {
            self.inherited(parent, depth + 1)
                .map(|above| Above {
                    page: self.page(parent).or(above.page),
                })
        } else {
            None
        };
        self.parents.insert(above, known);
        known
    }

    fn element(
        &mut self,
        element: &Dictionary,
        page: Option<u32>,
        active: Option<&mut Active>,
        depth: usize,
    ) {
        let Some(left) = self.left.checked_sub(1).filter(|_| depth < MAX_DEPTH) else {
            return;
        };
        self.left = left;
        let page = self.page(element).or(page);
        let own = replacement(&self.document, element).map(|text| {
            self.elements += 1;
            Active {
                element: self.elements,
                text,
                first_page: None,
            }
        });
        let Some(kids) = element.get("K") else { return };
        let Ok(kids) = self.document.resolve_object(kids) else {
            return;
        };
        let mut own = own;
        let mut active = own.as_mut().or(active);
        let kids = match kids {
            Object::Array(kids) => kids,
            kid => vec![kid],
        };
        for kid in &kids {
            self.kid(kid, page, active.as_deref_mut(), depth);
        }
    }

    fn kid(&mut self, kid: &Object, page: Option<u32>, active: Option<&mut Active>, depth: usize) {
        match kid {
            Object::Integer(mcid) => {
                let scope = McidScope::Page(page.unwrap_or(0));
                self.piece(scope, *mcid, active);
            }
            Object::Dictionary(kid) if kid.contains_key("MCID") => {
                let mcid = kid.get("MCID").and_then(Object::as_integer);
                let page = self.page(kid).or(page).unwrap_or(0);
                if let Some(mcid) = mcid {
                    self.piece(self.scope(kid, page), mcid, active);
                }
            }
            Object::Dictionary(kid) => self.element(kid, page, active, depth + 1),
            Object::Reference(object) if active.is_some() => {
                if let Ok(Object::Dictionary(kid)) = self.document.load_object(*object)
                    && replacement(&self.document, &kid).is_none()
                {
                    self.kid(&Object::Dictionary(kid), page, active, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// The content that numbers a marked piece: a form or a pattern when named, else the page.
    fn scope(&self, kid: &Dictionary, page: u32) -> McidScope {
        let stream = kid.get("Stm").and_then(Object::as_reference);
        let form = stream.filter(|&stream| {
            self.document.load_object(stream).is_ok_and(|object| {
                let kind = object.as_dict().and_then(|entries| entries.get("Subtype"));
                kind.and_then(Object::as_name) == Some("Form")
            })
        });
        form.map_or(McidScope::Page(page), McidScope::Form)
    }

    fn piece(&mut self, scope: McidScope, mcid: i64, active: Option<&mut Active>) {
        let (Some(active), Ok(mcid)) = (active, u32::try_from(mcid)) else {
            return;
        };
        let writes = match scope {
            McidScope::Page(page) => *active.first_page.get_or_insert(page) == page,
            _ => true,
        };
        let piece = Piece {
            element: active.element,
            order: self.found.pieces.len(),
            text: writes.then(|| active.text.clone()),
        };
        self.found.pieces.insert((scope, mcid), piece);
    }
}

fn replacement(document: &PdfDocument, element: &Dictionary) -> Option<Arc<str>> {
    let text = document.resolve_object(element.get("ActualText")?).ok()?;
    let text = decode_pdf_text_string(text.as_string()?);
    (!text.is_empty()).then(|| text.into())
}
