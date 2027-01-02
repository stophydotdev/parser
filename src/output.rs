use crate::{CanonicalSource, Robots};

/// What a document says about itself: a web page's `<title>`, `<meta>` and `<link>` tags, the
/// document properties of Office and OpenDocument files, a PDF's information dictionary, or a
/// feed's title. RTF, CSV and sitemaps have none.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
#[non_exhaustive]
pub struct Metadata {
    /// The page's `<title>`, or its Open Graph title when it has none.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub title: Option<String>,
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub description: Option<String>,
    /// The `lang` of the `<html>` element, such as `en` or `pt-BR`.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub language: Option<String>,
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub author: Option<String>,
    /// When the document was first published, as the document writes it.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub published: Option<String>,
    /// When the document last changed, as the document writes it.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub modified: Option<String>,
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub site_name: Option<String>,
    /// The address the page names as its own, resolved against the base URL.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub canonical_url: Option<String>,
    /// Which HTML tag supplied the canonical URL, absent when neither tag supplied one.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub canonical_source: Option<CanonicalSource>,
    /// Restrictions from all generic robots meta tags, excluding headers and bot-specific tags.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub robots: Option<Robots>,
    /// The preview image the page offers for sharing, resolved against the base URL.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub image: Option<String>,
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub favicon: Option<String>,
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub keywords: Vec<String>,
    /// Every `<meta>` tag with content, keyed by its `name`, `property`, `itemprop` or
    /// `http-equiv`, so callers can read tags the fields above do not cover.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub tags: Vec<MetaTag>,
    /// The page's RSS and Atom feeds from `<link rel="alternate">`, resolved against the base
    /// URL, in document order.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub feeds: Vec<String>,
    /// The page's translations from `<link rel="alternate" hreflang>`, in document order.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Vec::is_empty")
    )]
    pub alternates: Vec<Alternate>,
}

/// A translation of the page, from a `<link rel="alternate" hreflang>` tag.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Alternate {
    /// The translation's address, resolved against the base URL.
    pub href: String,
    /// The language and region it is for, such as `fr` or `x-default`.
    pub hreflang: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct MetaTag {
    pub name: String,
    pub content: String,
}

/// A link in the converted content, once per address, in the order it first appears.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Link {
    /// The address, resolved against the base URL.
    pub url: String,
    /// The link's visible text, or the alternative text of the image it wraps.
    pub text: String,
}

/// An image in the converted content, once per address, in the order it first appears.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Image {
    /// The address, resolved against the base URL. Inline `data:` images are left out, unless
    /// [`crate::Images::Inline`] keeps them.
    pub url: String,
    pub alt: String,
}

/// An item a feed lists, an address a sitemap lists, or a sitemap a sitemap index lists, in
/// the order the document lists them.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct Entry {
    /// The address as the document writes it: a feed item's link, or a sitemap's `<loc>`.
    pub url: String,
    /// A feed item's title as plain text. Sitemaps give none.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub title: Option<String>,
    /// When the entry last changed, as the document writes it: an Atom entry's `updated`, an
    /// RSS item's `pubDate`, or a sitemap's `lastmod`.
    #[cfg_attr(
        feature = "serialization",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub updated: Option<String>,
    /// Whether the address is another sitemap, as each entry of a sitemap index is.
    pub is_sitemap: bool,
}

/// A heading of the converted Markdown and the page it is on.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Heading {
    /// 1 for `#` through 6 for `######`.
    pub level: u8,
    pub text: String,
    pub page: usize,
}

/// A piece of the Markdown sized for search and retrieval, with what to cite it by.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
pub struct Chunk {
    pub text: String,
    pub first_page: usize,
    pub last_page: usize,
    /// The headings the chunk sits under, outermost first.
    pub headings: Vec<String>,
}

/// Whether a page needs optical character recognition (OCR) to be read, judged from what the
/// page draws, without models. Only PDF pages are judged; every other page is
/// [`Ocr::NotNeeded`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
#[non_exhaustive]
pub enum Ocr {
    /// The Markdown holds the page's text, or the page draws neither text nor images.
    #[default]
    NotNeeded,
    /// The page is a scan. Either it draws no text, but images that cover a tenth of it or
    /// more, and its Markdown is empty; or one image covers at least 65% of it and its only
    /// text is at most 64 characters in the top or bottom 12% of the page, such as a header,
    /// footer or page number stamped on the scan, and its Markdown holds only that text. OCR of
    /// the images reads the rest.
    Needed,
}

impl Ocr {
    #[cfg(feature = "serialization")]
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes the field by reference"
    )]
    pub(crate) fn is_not_needed(&self) -> bool {
        *self == Self::NotNeeded
    }
}

/// Whether a web page needs a browser to show its content, judged from its HTML. Every other
/// page is [`Render::NotNeeded`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
#[non_exhaustive]
pub enum Render {
    /// The Markdown holds what the page shows, or the page shows nothing either way.
    #[default]
    NotNeeded,
    /// Scripts without readable text, or an app shell with at most 32 visible
    /// characters before filtering, suggest a browser is needed.
    Needed,
}

impl Render {
    #[cfg(feature = "serialization")]
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes the field by reference"
    )]
    pub(crate) fn is_not_needed(&self) -> bool {
        *self == Self::NotNeeded
    }
}

/// The values of one [`crate::AttributeQuery`], in document order.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Attributes {
    pub selector: String,
    pub attribute: String,
    pub values: Vec<String>,
}
