/// Where an HTML page's canonical URL came from. Allow for future sources when matching.
///
/// ```compile_fail,E0004
/// use stophy_parser::CanonicalSource;
/// fn label(source: CanonicalSource) -> &'static str {
///     match source {
///         CanonicalSource::Link => "canonical",
///         CanonicalSource::OpenGraph => "og:url",
///     }
/// }
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
#[non_exhaustive]
pub enum CanonicalSource {
    /// An explicit `<link rel="canonical">`.
    Link,
    /// The fallback `og:url` property.
    OpenGraph,
}

/// Restrictions combined across robots meta tags. `none` sets both flags.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Robots {
    pub noindex: bool,
    pub nofollow: bool,
}

/// References from the original HTML before selecting or cleaning content.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct PageReferences {
    /// The first occurrence of each address in [`crate::page_links`] order.
    pub links: Vec<PageLink>,
    /// Image addresses as returned by [`crate::page_images`], regardless of Markdown image settings.
    pub images: Vec<String>,
}

/// The first link to an address, including empty anchors and image maps.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct PageLink {
    pub url: String,
    /// Anchor text including image alternatives.
    pub text: String,
    /// The decoded `rel` attribute, empty when absent.
    pub rel: String,
}
