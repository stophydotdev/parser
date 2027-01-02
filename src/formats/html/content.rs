use super::classify::{
    BODY, CAPTION, CHROME, COMMENTS, CONSENT, EXAMPLE, HEADER, JUNK, META, MODAL, NEGATIVE,
    POSITIVE, PROMO, RELATED, SHARE,
};
use super::forum::POST_CHROME;
use super::kind::Kind;
use super::parse::{ARTICLE_BODY, DROPPED, Document, HIDDEN, Node, ROLE_CHROME, ROLE_MAIN, SPACE};
use super::product::PRODUCT_CHROME;
use super::section::{
    PROSE_LINKED, heading_controls, is_titled, is_titled_prose, permalinks, repeats_title, title,
};
use super::table::is_data_table;
use super::tag::Tag;
use super::{area, forum, lead, listing, notice, product, related};

/// A pass that finds less text than this is retried with fewer removals.
const ENOUGH_TEXT: u32 = 500;
/// Shorter text is still accepted when it sits in an element marked as the article body.
const SHORT_TEXT: u32 = 140;
/// The shortest text that counts as a paragraph when scoring.
const PARAGRAPH_TEXT: u32 = 25;
/// A list or paragraph with more of its text in links than this is navigation.
const LINKED: f32 = 0.7;
/// A page with more of its text in links than this is an index of other pages.
const INDEX_LINKED: f32 = 0.3;
/// Class names that leave less than one part in this many of an area do not name furniture.
const MISNAMED: u32 = 4;
/// Unlinked text longer than this reads as a sentence.
const SENTENCE_TEXT: u32 = 80;
/// A list of at least this many links is a card, when a picture comes with them.
const CARD_LINKS: u16 = 3;
/// No line about the text, such as its author, date or tags, is longer than this.
const DETAIL_TEXT: u32 = 200;
const CAPTION_TEXT: u32 = 400;
const SHARE_TEXT: u32 = 500;
/// No count of comments, such as "12 comments", is longer than this.
const COUNT_TEXT: u32 = 24;
/// No such count holds more nodes than this, so checking every one stays linear.
const COUNT_NODES: u32 = 16;
/// Forum and product furniture holding more than this share of the text is content.
const KEEP_SHARE: f32 = 0.4;

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
enum Material {
    #[default]
    Empty,
    Text,
    Figure,
    Example,
}

/// Text measurements of one subtree, excluding hidden content.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Stat {
    pub chars: u32,
    pub links: u32,
    /// Links with an address.
    pub anchors: u16,
    commas: u32,
    /// Characters of text that sit directly in this element rather than in a nested block.
    inline: u32,
    pub paragraphs: u16,
    images: u16,
    pub items: u16,
    inputs: u16,
    pub headings: u32,
    /// Characters inside `<blockquote>`, such as an embedded post.
    quoted: u32,
    /// Characters inside `<pre>`, such as a code sample.
    preformatted: u32,
    has_blocks: bool,
    material: Material,
}

impl Stat {
    fn add(&mut self, other: &Self) {
        self.chars += other.chars;
        self.links += other.links;
        self.anchors = self.anchors.saturating_add(other.anchors);
        self.commas += other.commas;
        self.paragraphs = self.paragraphs.saturating_add(other.paragraphs);
        self.images = self.images.saturating_add(other.images);
        self.items = self.items.saturating_add(other.items);
        self.inputs = self.inputs.saturating_add(other.inputs);
        self.headings += other.headings;
        self.quoted += other.quoted;
        self.preformatted += other.preformatted;
    }

    fn subtract(&mut self, other: &Self) {
        self.chars = self.chars.saturating_sub(other.chars);
        self.links = self.links.saturating_sub(other.links);
        self.anchors = self.anchors.saturating_sub(other.anchors);
        self.commas = self.commas.saturating_sub(other.commas);
        self.paragraphs = self.paragraphs.saturating_sub(other.paragraphs);
        self.images = self.images.saturating_sub(other.images);
        self.items = self.items.saturating_sub(other.items);
        self.inputs = self.inputs.saturating_sub(other.inputs);
        self.headings = self.headings.saturating_sub(other.headings);
        self.quoted = self.quoted.saturating_sub(other.quoted);
        self.preformatted = self.preformatted.saturating_sub(other.preformatted);
    }

    pub(super) fn link_density(&self) -> f32 {
        if self.chars == 0 {
            0.0
        } else {
            self.links as f32 / self.chars as f32
        }
    }

    /// Mostly quoted text, such as an embedded social media post.
    fn is_quote(&self) -> bool {
        self.chars > 0 && self.quoted * 5 >= self.chars * 4
    }

    /// Mostly preformatted text, such as a code sample with a button to copy it.
    fn is_sample(&self) -> bool {
        self.chars > 0 && self.preformatted * 2 >= self.chars
    }
}

/// What to render: the chosen subtrees in document order, and the nodes removed inside them.
pub(super) struct Selection {
    pub roots: Vec<u32>,
    pub removed: Vec<bool>,
}

impl Selection {
    pub(super) fn whole(document: &Document) -> Self {
        Self {
            roots: vec![0],
            removed: vec![false; document.nodes.len()],
        }
    }
}

fn is_excluded(flags: u32) -> bool {
    flags & (HIDDEN | DROPPED) != 0
}

/// Measures every subtree in one pass from the last node to the first.
pub(super) fn stats(document: &Document) -> Vec<Stat> {
    let nodes = &document.nodes;
    let mut stats = vec![Stat::default(); nodes.len()];
    for index in (1..nodes.len()).rev() {
        let node = nodes[index];
        let mut stat = stats[index];
        match node.tag {
            Tag::Text => {
                let (chars, commas) = measure(document.str(node.value).as_bytes());
                stat.chars = chars;
                stat.commas = commas;
                stat.inline = chars;
                if chars > 0 {
                    stat.material = Material::Text;
                }
            }
            Tag::A if !node.value.is_empty() => {
                stat.links = if is_jump(document.str(node.value)) {
                    stat.chars * 3 / 10
                } else {
                    stat.chars
                };
                stat.anchors = stat.anchors.saturating_add(1);
            }
            Tag::P => stat.paragraphs = stat.paragraphs.saturating_add(1),
            Tag::Div if !stat.has_blocks && stat.chars > 0 => {
                stat.paragraphs = stat.paragraphs.saturating_add(1);
            }
            Tag::Table if is_data_table(document, index as u32) => {
                stat.material = Material::Example
            }
            Tag::Pre if stat.material != Material::Empty => {
                stat.material = Material::Example;
                stat.preformatted = stat.chars;
            }
            Tag::Figure if stat.material == Material::Text => stat.material = Material::Figure,
            Tag::Img => {
                stat.images = stat.images.saturating_add(1);
                if !document.str(node.label).trim().is_empty() {
                    stat.material = Material::Text;
                }
            }
            Tag::Li => stat.items = stat.items.saturating_add(1),
            Tag::Input => stat.inputs = stat.inputs.saturating_add(1),
            Tag::Blockquote => stat.quoted = stat.chars,
            tag if tag.is_heading() => stat.headings = stat.chars,
            _ => {}
        }
        stats[index] = stat;
        if is_excluded(node.flags) {
            continue;
        }
        let parent = &mut stats[node.parent as usize];
        parent.add(&stat);
        if node.flags & (JUNK | ROLE_CHROME) == 0 && !is_chrome_tag(node.tag) {
            parent.material = parent.material.max(stat.material);
        }
        if node.tag.is_block() && node.tag != Tag::Br {
            parent.has_blocks = true;
        } else {
            parent.inline += stat.inline;
        }
    }
    stats
}

/// Whether a link jumps within the page, such as to a footnote. Readability counts such a
/// link's text at 30% when it measures link density.
fn is_jump(href: &str) -> bool {
    let href = href.trim();
    href.len() > 1 && href.starts_with('#')
}

/// Counts the characters that are not whitespace, and the commas, including the full-width one.
fn measure(text: &[u8]) -> (u32, u32) {
    let mut chars = 0;
    let mut commas = 0;
    for (index, &byte) in text.iter().enumerate() {
        chars += u32::from(!byte.is_ascii_whitespace() && (byte & 0xc0) != 0x80);
        commas += u32::from(
            byte == b','
                || (byte == 0x8c
                    && index >= 2
                    && text[index - 2] == 0xef
                    && text[index - 1] == 0xbc),
        );
    }
    (chars, commas)
}

fn class_weight(flags: u32) -> f32 {
    let mut weight = 0.0;
    if flags & POSITIVE != 0 {
        weight += 25.0;
    }
    if flags & NEGATIVE != 0 {
        weight -= 25.0;
    }
    if flags & (BODY | ARTICLE_BODY) != 0 {
        weight += 25.0;
    }
    weight
}

fn tag_weight(tag: Tag) -> f32 {
    match tag {
        Tag::Div => 5.0,
        Tag::Pre | Tag::Td | Tag::Blockquote => 3.0,
        Tag::Address | Tag::Ol | Tag::Ul | Tag::Dl | Tag::Dd | Tag::Dt | Tag::Li | Tag::Form => {
            -3.0
        }
        Tag::Th => -5.0,
        tag if tag.is_heading() => -5.0,
        _ => 0.0,
    }
}

pub(super) fn is_chrome_tag(tag: Tag) -> bool {
    matches!(
        tag,
        Tag::Nav | Tag::Aside | Tag::Footer | Tag::Header | Tag::Dialog | Tag::Menu | Tag::Form
    )
}

/// Whether an element is a line about the text, such as its author, date or tags.
pub(super) fn is_detail(node: &Node, stat: &Stat) -> bool {
    node.flags & META != 0 && stat.chars < DETAIL_TEXT
}

/// Whether an element named for comments only counts them, such as "12 comments".
fn is_count(document: &Document, stats: &[Stat], index: u32) -> bool {
    let end = document.nodes[index as usize].end;
    stats[index as usize].chars <= COUNT_TEXT
        && end - index <= COUNT_NODES
        && document.nodes[index as usize + 1..end as usize]
            .iter()
            .any(|node| {
                node.tag == Tag::Text
                    && document
                        .str(node.value)
                        .bytes()
                        .any(|byte| byte.is_ascii_digit())
            })
}

/// Whether a block is prose rather than a banner: at least two paragraphs, mostly not links.
fn is_prose(stat: &Stat) -> bool {
    stat.paragraphs >= 2 && stat.link_density() <= PROSE_LINKED
}

fn belongs_to_section(document: &Document, index: u32, allow_main: bool) -> bool {
    let nodes = &document.nodes;
    let mut ancestor = nodes[index as usize].parent;
    while ancestor != 0 {
        if matches!(nodes[ancestor as usize].tag, Tag::Article | Tag::Section)
            || (allow_main && nodes[ancestor as usize].tag == Tag::Main)
        {
            return true;
        }
        ancestor = nodes[ancestor as usize].parent;
    }
    false
}

fn is_marked_body(node: &Node) -> bool {
    node.tag == Tag::Article || node.flags & (BODY | ARTICLE_BODY) != 0
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Pass {
    /// A forum thread, a listing or a product page's main element: drops chrome by tag, role
    /// and class, keeping a thread's comments, then cleans only post controls and link lists.
    Area,
    /// Drops landmark chrome and boilerplate by class name, then cleans conditionally.
    Strict,
    /// Keeps elements that only their class names mark as boilerplate, except comments.
    Loose,
    /// Drops only hidden content and cleans nothing.
    Bare,
}

impl Pass {
    fn is_area(self) -> bool {
        self == Self::Area
    }

    fn is_strict(self) -> bool {
        self == Self::Strict || self.is_area()
    }
}

/// Picks the main content: a forum's thread or a product page's main element when the page
/// has one, or else the best of passes that retry with fewer removals when one finds too
/// little text. A listing, such as a product grid, takes the article's place when no pass
/// finds enough text, or when the article holds the listing and the listing holds most of
/// the article's text.
pub(super) fn select(document: &Document, stats: &[Stat], kind: Kind) -> Selection {
    let area = (kind.forum.then(|| forum::thread(document, stats)))
        .flatten()
        .or_else(|| {
            kind.product
                .then(|| product::main(document, stats))
                .flatten()
        });
    if let Some(selection) =
        area.and_then(|area| area_selection(document, stats, area, Pass::Area, kind))
    {
        return selection;
    }
    let listing = listing::find(document, stats);
    let as_listing = |listing| {
        let area = main_holding(document, listing).unwrap_or(listing);
        area_selection(document, stats, area, Pass::Area, kind)
    };
    let mut best: Option<(u32, Selection)> = None;
    let mut working = Vec::with_capacity(stats.len());
    for pass in [Pass::Strict, Pass::Loose, Pass::Bare] {
        if pass == Pass::Bare
            && !kind.article
            && let Some(selection) = listing
                .and_then(as_listing)
                .or_else(|| short_page(document, stats, kind))
        {
            return selection;
        }
        working.clear();
        working.extend_from_slice(stats);
        let selection = select_with(document, &mut working, pass, kind);
        let length: u32 = selection
            .roots
            .iter()
            .map(|&root| working[root as usize].chars)
            .sum();
        let marked = length >= SHORT_TEXT
            && (kind.article || length * MISNAMED > stats[0].chars)
            && marks_body(document, &selection.roots);
        if length >= ENOUGH_TEXT || marked {
            let holds_listing = listing.filter(|&listing| {
                working[listing as usize].chars * 2 > length
                    && selection
                        .roots
                        .iter()
                        .any(|&root| kept_inside(document, &selection.removed, listing, root))
            });
            return holds_listing.and_then(as_listing).unwrap_or(selection);
        }
        if best.as_ref().is_none_or(|(longest, _)| length > *longest) {
            best = Some((length, selection));
        }
    }
    if let Some(selection) = listing.and_then(as_listing) {
        return selection;
    }
    best.map_or_else(|| Selection::whole(document), |(_, selection)| selection)
}

/// What a page with little text shows without its menus and footers: its main element, or else
/// the whole page when it has a title. Class names that would take most of the text away say
/// nothing about it, so then only landmarks and comments go.
fn short_page(document: &Document, stats: &[Stat], kind: Kind) -> Option<Selection> {
    let main = product::main(document, stats);
    let area = main.unwrap_or(0);
    [Pass::Area, Pass::Loose].into_iter().find_map(|names| {
        let (selection, chars) = cleaned_area(document, stats, area, (names, Pass::Area), kind);
        let titled = main.is_some() || holds_kept_title(document, &selection.removed, 0);
        (titled && chars * 2 > stats[area as usize].chars).then_some(selection)
    })
}

/// Selects `area` with the page's title, cleaned as an area, when any of its text survives.
/// When class names take nearly all of it away, such as a front page of `promo` cards, only
/// landmarks and comments go.
fn area_selection(
    document: &Document,
    stats: &[Stat],
    area: u32,
    pass: Pass,
    kind: Kind,
) -> Option<Selection> {
    let (selection, chars) = cleaned_area(document, stats, area, (pass, pass), kind);
    if !kind.is_known() && chars * MISNAMED < stats[area as usize].chars {
        let (named, most) = cleaned_area(document, stats, area, (Pass::Loose, pass), kind);
        if chars * MISNAMED < most {
            return Some(named);
        }
    }
    (chars > 0).then_some(selection)
}

/// Selects `area` with the page's title, and counts the text that survives: the first pass
/// says what is furniture, the second how the rest is cleaned.
fn cleaned_area(
    document: &Document,
    stats: &[Stat],
    area: u32,
    (names, pass): (Pass, Pass),
    kind: Kind,
) -> (Selection, u32) {
    let mut working = stats.to_vec();
    let mut roots = lead::before(document, &working, area, kind);
    roots.push(area);
    let junk = junk(document, &working, names, kind, &roots);
    let selection = clean(document, &mut working, &junk, roots, pass, kind);
    let chars = selection
        .roots
        .iter()
        .map(|&root| working[root as usize].chars)
        .sum();
    (selection, chars)
}

fn marks_body(document: &Document, roots: &[u32]) -> bool {
    let nodes = &document.nodes;
    roots.iter().any(|&root| {
        let mut index = root;
        while index != 0 {
            if is_marked_body(&nodes[index as usize]) {
                return true;
            }
            index = nodes[index as usize].parent;
        }
        nodes[root as usize..nodes[root as usize].end as usize]
            .iter()
            .any(is_marked_body)
    })
}

fn select_with(document: &Document, stats: &mut [Stat], pass: Pass, kind: Kind) -> Selection {
    let junk = junk(document, stats, pass, kind, &[]);
    let scores = scores(document, stats, &junk);
    let top = top_candidate(document, stats, &junk, &scores);
    if let Some(selection) = top
        .and_then(|top| main_around(document, stats, &junk, top, kind))
        .and_then(|main| area_selection(document, stats, main, Pass::Area, kind))
    {
        return selection;
    }
    let roots = match top {
        Some(top) => {
            let top = sectioned(document, stats, &junk, top);
            let joined = with_siblings(document, stats, &junk, &scores, top);
            let titled = kind.article
                || joined
                    .iter()
                    .any(|&root| holds_kept_title(document, &junk, root));
            let mut roots = match joined.first() {
                Some(&first) if !titled => lead::before(document, stats, first, kind),
                _ => Vec::new(),
            };
            roots.extend(joined);
            roots
        }
        None => vec![0],
    };
    clean(document, stats, &junk, roots, pass, kind)
}

/// The `<main>` element, or `role="main"`, around a top candidate that the page did not mark
/// as its body: the page says that element holds its content, so its title and introduction
/// come with the scored block. It may be the top candidate itself. A page that declares itself
/// an article needs it only when the top candidate holds less than half of the element's prose,
/// since what an article's main element adds to its story is other stories. A marked body that
/// is largely links is an index, whose lists cleaning for an article would take away.
fn main_around(
    document: &Document,
    stats: &[Stat],
    junk: &[bool],
    top: u32,
    kind: Kind,
) -> Option<u32> {
    let nodes = &document.nodes;
    let indexes = !kind.article && stats[top as usize].link_density() > INDEX_LINKED;
    if is_marked_body(&nodes[top as usize]) && !indexes {
        return None;
    }
    let main = main_holding(document, top).filter(|&main| !junk[main as usize])?;
    let prose = |index: u32| stats[index as usize].chars - stats[index as usize].links;
    (!kind.article || prose(top) * 2 < prose(main)).then_some(main)
}

/// The main element around `area`, or `area` itself when it is one.
fn main_holding(document: &Document, mut area: u32) -> Option<u32> {
    while area != 0 {
        let node = document.nodes[area as usize];
        if node.tag == Tag::Main || node.flags & ROLE_MAIN != 0 {
            return Some(area);
        }
        area = node.parent;
    }
    None
}

/// Whether `root` holds an `<h1>`, itself included, that is not in a removed subtree.
fn holds_kept_title(document: &Document, removed: &[bool], root: u32) -> bool {
    let nodes = &document.nodes;
    let mut index = root;
    while index < nodes[root as usize].end {
        if removed[index as usize] {
            index = nodes[index as usize].end;
        } else if nodes[index as usize].tag == Tag::H1 {
            return true;
        } else {
            index += 1;
        }
    }
    false
}

/// The article that the top candidate is one titled section of, so the article's title,
/// introduction and every section come with it: the parent of a titled top candidate with a
/// titled sibling styled alike, unless the parent is the page's body or furniture.
fn sectioned(document: &Document, stats: &[Stat], junk: &[bool], top: u32) -> u32 {
    let parent = document.nodes[top as usize].parent;
    let promoted = parent != 0
        && document.nodes[parent as usize].tag != Tag::Body
        && !junk[parent as usize]
        && title(document, top).is_some()
        && element_children(document, parent).any(|sibling| {
            sibling != top
                && !junk[sibling as usize]
                && document.nodes[sibling as usize].same_style(&document.nodes[top as usize])
                && is_titled(document, stats, sibling)
        });
    if promoted { parent } else { top }
}

/// Marks page furniture: hidden content, landmark chrome and boilerplate by class name, and,
/// in strict passes on forums and product pages, their own furniture unless it holds the
/// title or more than [`KEEP_SHARE`] of the text. Neither the `kept` subtrees, the last of
/// which is the area whose text that share is of, nor their ancestors are ever junk, and no
/// part of a heading, nor a table's header cell, is junk by its class.
fn junk(document: &Document, stats: &[Stat], pass: Pass, kind: Kind, kept: &[u32]) -> Vec<bool> {
    let nodes = &document.nodes;
    let total = stats[0].chars as f32;
    let classes = match pass {
        Pass::Area if kind.forum => JUNK & !COMMENTS,
        Pass::Strict | Pass::Area => JUNK,
        Pass::Loose | Pass::Bare => COMMENTS,
    };
    let page_chrome = if pass.is_strict() {
        (if kind.forum { POST_CHROME } else { 0 }) | if kind.product { PRODUCT_CHROME } else { 0 }
    } else {
        0
    };
    let area = kept
        .last()
        .map_or(total, |&area| stats[area as usize].chars as f32);
    let about_cookies = notice::is_subject(document);
    let mut holds_body = vec![false; nodes.len()];
    let mut holds_title = vec![false; nodes.len()];
    let mut titled = vec![false; nodes.len()];
    for index in (1..nodes.len()).rev() {
        let node = nodes[index];
        if node.tag == Tag::Main
            || node.flags & (ROLE_MAIN | ARTICLE_BODY | BODY) != 0
            || kept.contains(&(index as u32))
        {
            holds_body[index] = true;
        }
        if holds_body[index] {
            holds_body[node.parent as usize] = true;
        }
        if node.tag == Tag::H1 || holds_title[index] {
            holds_title[index] = true;
            holds_title[node.parent as usize] = true;
        }
        if pass.is_strict()
            && node.tag.is_heading()
            && node.flags & (RELATED | COMMENTS | PROMO | SHARE) & classes != 0
            && element_children(document, node.parent).next() == Some(index as u32)
        {
            titled[node.parent as usize] = true;
        }
    }
    let mut junk = vec![false; nodes.len()];
    let mut in_heading = vec![false; nodes.len()];
    for index in 1..nodes.len() {
        let node = nodes[index];
        let parent = nodes[node.parent as usize];
        in_heading[index] = parent.tag.is_heading() || in_heading[node.parent as usize];
        if junk[node.parent as usize] {
            junk[index] = true;
            continue;
        }
        if node.tag == Tag::Text {
            continue;
        }
        if is_excluded(node.flags) {
            junk[index] = true;
            continue;
        }
        if pass == Pass::Bare
            || holds_body[index]
            || (matches!(node.tag, Tag::Article | Tag::Body) && !titled[index])
        {
            continue;
        }
        let by_page = node.flags & page_chrome != 0
            && !holds_title[index]
            && stats[index].chars as f32 <= KEEP_SHARE * area;
        let mut marks = node.flags & classes;
        if about_cookies && node.flags & CONSENT != 0 {
            marks &= !MODAL;
        }
        if marks & COMMENTS != 0 && is_count(document, stats, index as u32) {
            marks &= !COMMENTS;
        }
        let calls_to_action =
            pass.is_area() && marks == PROMO && node.tag == Tag::A && !kind.article;
        let heads_content = marks == CHROME
            && !kind.article
            && (holds_title[index]
                && (pass.is_area() || belongs_to_section(document, index as u32, true))
                || pass.is_area() && node.flags & HEADER != 0 && stats[index].headings > 0);
        let by_class = (marks != 0
            && !heads_content
            && !calls_to_action
            && !in_heading[index]
            && node.tag != Tag::Th
            && !stats[index].is_quote()
            && (node.flags & COMMENTS != 0
                || !(stats[index].is_sample()
                    || is_titled_prose(document, stats, index as u32)
                    || (holds_title[index] && is_prose(&stats[index])))))
            || by_page;
        let holds_prose = pass.is_area()
            && node.tag == Tag::Form
            && (stats[index].paragraphs > 0 || holds_title[index]);
        let marked = titled[index]
            || by_class
            || (is_chrome_tag(node.tag)
                && !holds_prose
                && !is_embedded(document, stats, index as u32))
            || node.flags & ROLE_CHROME != 0;
        let holds_page = stats[index].chars as f32 > 0.5 * total;
        junk[index] =
            marked && (titled[index] || node.flags & COMMENTS & classes != 0 || !holds_page);
    }
    junk
}

/// Whether a header or an aside is part of the text around it rather than the page's chrome.
fn is_embedded(document: &Document, stats: &[Stat], index: u32) -> bool {
    let node = document.nodes[index as usize];
    let stat = stats[index as usize];
    match node.tag {
        Tag::Header => belongs_to_section(document, index, true),
        Tag::Aside => {
            node.flags & JUNK == 0
                && stat.inputs == 0
                && stat.material >= Material::Figure
                && stat.link_density() <= PROSE_LINKED
                && belongs_to_section(
                    document,
                    index,
                    stat.material == Material::Example && node.flags & EXAMPLE != 0,
                )
        }
        _ => false,
    }
}

/// Scores containers by the paragraphs inside them, the way Mozilla Readability does: each
/// paragraph adds to its parent in full and to further ancestors in smaller shares.
fn scores(document: &Document, stats: &[Stat], junk: &[bool]) -> Vec<Option<f32>> {
    let nodes = &document.nodes;
    let mut scores: Vec<Option<f32>> = vec![None; nodes.len()];
    for index in 1..nodes.len() {
        let node = nodes[index];
        if junk[index] || !node.tag.is_block() || node.tag == Tag::Li {
            continue;
        }
        let stat = stats[index];
        let paragraph = matches!(node.tag, Tag::P | Tag::Pre | Tag::Td) || node.tag.is_heading();
        let (length, first) = if paragraph || !stat.has_blocks {
            (stat.chars, node.parent)
        } else {
            (stat.inline, index as u32)
        };
        if length < PARAGRAPH_TEXT {
            continue;
        }
        let score = 1.0 + stat.commas as f32 + (length / 100).min(3) as f32;
        let mut ancestor = first;
        for level in 0..5 {
            if ancestor == 0 {
                break;
            }
            let slot = scores[ancestor as usize].get_or_insert_with(|| {
                let node = nodes[ancestor as usize];
                tag_weight(node.tag) + class_weight(node.flags)
            });
            *slot += score
                / match level {
                    0 => 1.0,
                    1 => 2.0,
                    _ => level as f32 * 3.0,
                };
            ancestor = nodes[ancestor as usize].parent;
        }
    }
    for (score, stat) in scores.iter_mut().zip(stats) {
        if let Some(score) = score {
            *score *= 1.0 - stat.link_density();
        }
    }
    scores
}

fn top_candidate(
    document: &Document,
    stats: &[Stat],
    junk: &[bool],
    scores: &[Option<f32>],
) -> Option<u32> {
    let nodes = &document.nodes;
    let score = |index: u32| scores[index as usize].unwrap_or(0.0);
    let candidates: Vec<u32> = (0..nodes.len() as u32)
        .filter(|&index| scores[index as usize].is_some())
        .collect();
    let mut top = candidates
        .iter()
        .copied()
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))?;

    let alternatives: Vec<u32> = candidates
        .iter()
        .copied()
        .filter(|&candidate| candidate != top && score(candidate) >= 0.75 * score(top))
        .collect();
    if alternatives.len() >= 3 {
        let mut ancestor = nodes[top as usize].parent;
        while ancestor != 0 {
            let shared = alternatives
                .iter()
                .filter(|&&alternative| is_inside(document, alternative, ancestor))
                .count();
            if shared >= 3 {
                top = ancestor;
                break;
            }
            ancestor = nodes[ancestor as usize].parent;
        }
    }

    let mut last = score(top);
    let mut ancestor = nodes[top as usize].parent;
    while ancestor != 0 {
        if let Some(ancestor_score) = scores[ancestor as usize] {
            if ancestor_score < last / 3.0 {
                break;
            }
            if ancestor_score > last {
                top = ancestor;
                break;
            }
            last = ancestor_score;
        }
        ancestor = nodes[ancestor as usize].parent;
    }

    while nodes[top as usize].parent != 0
        && !(nodes[top as usize].tag == Tag::Article
            && nodes[nodes[top as usize].parent as usize].tag == Tag::Main)
        && element_children(document, nodes[top as usize].parent).count() == 1
    {
        top = nodes[top as usize].parent;
    }

    if nodes[top as usize].flags & (BODY | ARTICLE_BODY) == 0 {
        let mut ancestor = nodes[top as usize].parent;
        while ancestor != 0 {
            let node = nodes[ancestor as usize];
            if node.flags & (BODY | ARTICLE_BODY) != 0 && !junk[ancestor as usize] {
                if stats[ancestor as usize].link_density() < 0.5 {
                    top = ancestor;
                }
                break;
            }
            ancestor = node.parent;
        }
    }
    Some(top)
}

/// Adds the siblings that continue the top candidate, such as an article split around an ad,
/// the title and introduction before it, and each heading that introduces a sibling it adds.
fn with_siblings(
    document: &Document,
    stats: &[Stat],
    junk: &[bool],
    scores: &[Option<f32>],
    top: u32,
) -> Vec<u32> {
    let nodes = &document.nodes;
    let parent = nodes[top as usize].parent;
    if parent == 0 {
        return vec![top];
    }
    let score = |index: u32| scores[index as usize].unwrap_or(0.0);
    let top_score = score(top);
    let threshold = (top_score * 0.2).max(10.0);
    let classes = POSITIVE | NEGATIVE | BODY;
    let top_classes = nodes[top as usize].flags & classes;
    let children: Vec<u32> = element_children(document, parent).collect();
    let introduced = |at: usize| {
        at.checked_sub(1).is_some_and(|before| {
            let heading = nodes[children[before] as usize];
            heading.tag.is_heading()
                && !junk[children[before] as usize]
                && heading.flags & NEGATIVE == 0
        })
    };
    let top_titled = title(document, top).is_some()
        || children
            .iter()
            .position(|&child| child == top)
            .is_some_and(introduced);
    let joined: Vec<bool> = children
        .iter()
        .enumerate()
        .map(|(at, &sibling)| {
            if sibling == top {
                return true;
            }
            if junk[sibling as usize] {
                return false;
            }
            let node = nodes[sibling as usize];
            let bonus = if top_classes != 0 && node.flags & classes == top_classes {
                top_score * 0.2
            } else {
                0.0
            };
            if score(sibling) + bonus >= threshold {
                return true;
            }
            let stat = stats[sibling as usize];
            if sibling < top && is_prose(&stat) && holds_heading(document, sibling, Tag::H1) {
                return true;
            }
            if top_titled
                && scores[sibling as usize].is_some()
                && (is_titled(document, stats, sibling)
                    || (introduced(at) && stat.link_density() <= PROSE_LINKED))
            {
                return true;
            }
            let introduces = sibling < top && node.tag == Tag::Div && !stat.has_blocks;
            (introduces && stat.chars > SENTENCE_TEXT && stat.link_density() < 0.25)
                || node.tag == Tag::P
                    && ((stat.chars > SENTENCE_TEXT && stat.link_density() < 0.25)
                        || (stat.chars > 0
                            && stat.chars <= SENTENCE_TEXT
                            && stat.links == 0
                            && ends_sentence(document, sibling)))
        })
        .collect();
    children
        .iter()
        .enumerate()
        .filter(|&(at, &sibling)| {
            joined[at]
                || (nodes[sibling as usize].tag.is_heading()
                    && !junk[sibling as usize]
                    && joined.get(at + 1) == Some(&true))
        })
        .map(|(_, &sibling)| sibling)
        .collect()
}

fn holds_heading(document: &Document, index: u32, tag: Tag) -> bool {
    let end = document.nodes[index as usize].end as usize;
    document.nodes[index as usize + 1..end]
        .iter()
        .any(|node| node.tag == tag)
}

fn ends_sentence(document: &Document, index: u32) -> bool {
    let end = document.nodes[index as usize].end as usize;
    let mut text = String::new();
    for child in &document.nodes[index as usize + 1..end] {
        if child.tag == Tag::Text {
            text.push_str(document.str(child.value));
        }
    }
    let text = text.trim_end();
    text.ends_with('.') || text.contains(". ")
}

/// Whether `node` is inside `root`, with neither it nor anything between them removed.
fn kept_inside(document: &Document, removed: &[bool], mut node: u32, root: u32) -> bool {
    loop {
        if removed[node as usize] {
            return false;
        }
        if node == root {
            return true;
        }
        if node == 0 {
            return false;
        }
        node = document.nodes[node as usize].parent;
    }
}

fn is_inside(document: &Document, mut node: u32, ancestor: u32) -> bool {
    while node != 0 {
        if node == ancestor {
            return true;
        }
        node = document.nodes[node as usize].parent;
    }
    false
}

pub(super) fn element_children(document: &Document, parent: u32) -> impl Iterator<Item = u32> + '_ {
    let end = document.nodes[parent as usize].end;
    let mut at = parent + 1;
    std::iter::from_fn(move || {
        while at < end {
            let index = at;
            let node = document.nodes[index as usize];
            at = node.end;
            if node.tag != Tag::Text {
                return Some(index);
            }
        }
        None
    })
}

/// Removes a subtree and takes its text out of every ancestor's measurements, which never
/// counted hidden content.
pub(super) fn remove(document: &Document, stats: &mut [Stat], removed: &mut [bool], index: u32) {
    removed[index as usize] = true;
    if is_excluded(document.nodes[index as usize].flags) {
        return;
    }
    let stat = stats[index as usize];
    let mut ancestor = document.nodes[index as usize].parent;
    loop {
        stats[ancestor as usize].subtract(&stat);
        if ancestor == 0 {
            break;
        }
        ancestor = document.nodes[ancestor as usize].parent;
    }
}

fn clean(
    document: &Document,
    stats: &mut [Stat],
    junk: &[bool],
    roots: Vec<u32>,
    pass: Pass,
    kind: Kind,
) -> Selection {
    let nodes = &document.nodes;
    let mut removed = vec![false; nodes.len()];
    for &root in &roots {
        let end = nodes[root as usize].end;
        let mut kept = Vec::new();
        let mut table_end = 0;
        let mut detail_end = 0;
        let mut index = root + 1;
        while index < end {
            let node = nodes[index as usize];
            if removed[index as usize] {
                index = node.end;
                continue;
            }
            let chars = stats[index as usize].chars;
            let drop = junk[index as usize]
                || (pass != Pass::Bare
                    && !stats[index as usize].is_sample()
                    && (is_caption(document, stats, index)
                        || (pass.is_strict()
                            && node.flags & SHARE != 0
                            && chars < SHARE_TEXT
                            && !stats[index as usize].is_quote())));
            if drop {
                remove(document, stats, &mut removed, index);
                index = node.end;
                continue;
            }
            if pass != Pass::Bare && node.tag.is_heading() {
                let controls = if element_children(document, node.parent).next() == Some(index) {
                    heading_controls(document, stats, node.parent)
                } else {
                    Vec::new()
                };
                for control in permalinks(document, index).into_iter().chain(controls) {
                    remove(document, stats, &mut removed, control);
                }
            }
            if node.tag == Tag::Table && index >= table_end && is_data_table(document, index) {
                table_end = node.end;
            }
            if is_detail(&node, &stats[index as usize]) {
                detail_end = detail_end.max(node.end);
            }
            kept.push((index, index < table_end.max(detail_end)));
            index += 1;
        }
        if pass == Pass::Bare {
            continue;
        }
        if kind.article || !pass.is_area() {
            related::remove_blocks(document, stats, &mut removed, root);
        }
        if pass.is_area() {
            area::tidy(document, stats, &mut removed, root);
            continue;
        }
        for &(index, settled) in kept.iter().rev() {
            if settled {
                continue;
            }
            let node = nodes[index as usize];
            let stat = stats[index as usize];
            if node.tag == Tag::Section && title(document, index).is_some() {
                let substantial = stat.chars > stat.headings
                    && class_weight(node.flags) >= 0.0
                    && (stat.material == Material::Example || stat.link_density() <= PROSE_LINKED);
                if substantial {
                    continue;
                }
            } else if is_titled_prose(document, stats, index) {
                continue;
            }
            let paragraph = node.tag == Tag::P || (node.tag == Tag::Div && !stat.has_blocks);
            let drop = if is_link_card(document, stats, index) {
                true
            } else if paragraph {
                stat.link_density() > LINKED
                    && stat.chars.saturating_sub(stat.links) <= SENTENCE_TEXT
                    && !is_credit(document, stats, index)
            } else {
                !is_announced(document, index)
                    && (matches!(
                        node.tag,
                        Tag::Div
                            | Tag::Section
                            | Tag::Ul
                            | Tag::Ol
                            | Tag::Table
                            | Tag::Form
                            | Tag::Fieldset
                            | Tag::Figure
                    ) || (node.tag == Tag::Other && stat.has_blocks))
                    && conditionally_removed(document, stats, index)
            };
            if drop {
                remove(document, stats, &mut removed, index);
            }
        }
        let mut index = root + 1;
        while index < end {
            let node = nodes[index as usize];
            if removed[index as usize] {
                index = node.end;
                continue;
            }
            if matches!(node.tag, Tag::H1 | Tag::H2)
                && (class_weight(node.flags) < 0.0
                    || (kind.article && node.tag == Tag::H1 && repeats_title(document, index)))
            {
                remove(document, stats, &mut removed, index);
                index = node.end;
                continue;
            }
            index += 1;
        }
    }
    Selection { roots, removed }
}

/// Whether an inline element is the card that opens over the link before it: a picture and a
/// list of links, inside a paragraph that says more.
fn is_link_card(document: &Document, stats: &[Stat], index: u32) -> bool {
    let nodes = &document.nodes;
    let node = nodes[index as usize];
    let stat = stats[index as usize];
    if node.tag != Tag::Span
        || stat.anchors < CARD_LINKS
        || stat.images == 0
        || stat.link_density() <= 0.9
        || !element_children(document, node.parent)
            .take_while(|&child| child < index)
            .last()
            .is_some_and(|before| nodes[before as usize].tag == Tag::A)
    {
        return false;
    }
    let mut around = node.parent;
    while around != 0 && !nodes[around as usize].tag.is_block() {
        around = nodes[around as usize].parent;
    }
    let paragraph = stats[around as usize];
    nodes[around as usize].tag == Tag::P
        && paragraph.chars.saturating_sub(paragraph.links) > SENTENCE_TEXT
}

/// Whether a short paragraph of one link directly follows a quote, so it says whose words
/// they are.
fn is_credit(document: &Document, stats: &[Stat], index: u32) -> bool {
    let nodes = &document.nodes;
    let parent = nodes[index as usize].parent;
    let stat = stats[index as usize];
    let mut before = index - 1;
    if nodes[index as usize].tag != Tag::P || stat.anchors != 1 || stat.chars > SENTENCE_TEXT {
        return false;
    }
    while before > parent
        && (nodes[before as usize].flags & SPACE != 0 || nodes[before as usize].parent != parent)
    {
        before = if nodes[before as usize].parent == parent {
            before - 1
        } else {
            nodes[before as usize].parent
        };
    }
    before > parent && nodes[before as usize].tag == Tag::Blockquote
}

/// Whether a list follows a paragraph that ends in a colon.
fn is_announced(document: &Document, index: u32) -> bool {
    let nodes = &document.nodes;
    let node = nodes[index as usize];
    let mut before = index - 1;
    if !matches!(node.tag, Tag::Ul | Tag::Ol) || before <= node.parent {
        return false;
    }
    while before > node.parent && nodes[before as usize].flags & SPACE != 0 {
        before -= 1;
    }
    let text = nodes[before as usize];
    text.tag == Tag::Text
        && nodes[text.parent as usize].tag == Tag::P
        && nodes[text.parent as usize].parent == node.parent
        && document.str(text.value).trim_end().ends_with(':')
}

/// Whether an element captions something other than a code sample or a table of data. An
/// element with a heading of its own, such as a product's details under its picture, is none.
fn is_caption(document: &Document, stats: &[Stat], index: u32) -> bool {
    let node = document.nodes[index as usize];
    let stat = stats[index as usize];
    let named = node.flags & CAPTION != 0 && stat.chars < CAPTION_TEXT && stat.headings == 0;
    (node.tag == Tag::Figcaption || named) && !captions_example(document, stats, index)
}

/// Whether a caption belongs to a figure that shows code or a table of data.
fn captions_example(document: &Document, stats: &[Stat], mut index: u32) -> bool {
    while index != 0 {
        index = document.nodes[index as usize].parent;
        if document.nodes[index as usize].tag == Tag::Figure {
            return stats[index as usize].material == Material::Example;
        }
    }
    false
}

/// Readability's test for a container that holds more furniture than prose.
fn conditionally_removed(document: &Document, stats: &[Stat], index: u32) -> bool {
    let node = document.nodes[index as usize];
    let stat = stats[index as usize];
    if stat.is_quote() || stat.is_sample() {
        return false;
    }
    let weight = class_weight(node.flags);
    if weight < 0.0 {
        return true;
    }
    if stat.commas >= 10 {
        return false;
    }
    let is_list = matches!(node.tag, Tag::Ul | Tag::Ol);
    let in_figure = node.tag == Tag::Figure
        || has_ancestor(document, index, Tag::Figure)
        || (stat.images > 0
            && element_children(document, index)
                .all(|child| document.nodes[child as usize].tag == Tag::Figure));
    let paragraphs = f32::from(stat.paragraphs);
    let images = f32::from(stat.images);
    let items = f32::from(stat.items) - 100.0;
    let inputs = f32::from(stat.inputs);
    let heading_density = if stat.chars == 0 {
        0.0
    } else {
        stat.headings as f32 / stat.chars as f32
    };
    let density = stat.link_density();
    (images > 1.0 && paragraphs / images < 0.5 && !in_figure)
        || (!is_list && items > paragraphs)
        || inputs > (paragraphs / 3.0).floor()
        || (!is_list
            && heading_density < 0.9
            && stat.chars < PARAGRAPH_TEXT
            && (images == 0.0 || images > 2.0)
            && !in_figure)
        || (!is_list && weight < 25.0 && density > 0.2)
        || (weight >= 25.0 && density > 0.5)
        || (is_list && density > LINKED)
}

fn has_ancestor(document: &Document, mut index: u32, tag: Tag) -> bool {
    while index != 0 {
        index = document.nodes[index as usize].parent;
        if document.nodes[index as usize].tag == tag {
            return true;
        }
    }
    false
}
