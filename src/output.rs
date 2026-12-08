/// What a document says about itself. Web pages fill it from `<title>`, `<meta>` and `<link>`
/// tags in the order the page gives them; other formats leave it empty for now.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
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
    /// The address, resolved against the base URL. Inline `data:` images are left out.
    pub url: String,
    pub alt: String,
}
