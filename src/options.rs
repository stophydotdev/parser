use crate::{Format, Stop};

/// How to parse a document. The names follow the Stophy API's `parse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseOptions {
    /// The pages to convert, counting from one. A range that runs past the last page stops
    /// there; one that starts past it is [`crate::ParseError::PageOutOfRange`].
    pub pages: Option<std::ops::RangeInclusive<usize>>,
    /// Reads the bytes as this format instead of detecting it. CSV and TSV have no
    /// magic bytes, so callers that know the format should say so.
    pub input_format: Option<Format>,
    /// The `Content-Type` header the bytes came with, such as `text/html; charset=windows-1251`,
    /// for callers that hold a response's headers apart from its body. It marks the bytes as a
    /// web page and names their character set. A raw HTTP response's own `Content-Type` wins.
    pub content_type: Option<String>,
    /// The web page's address, used to resolve relative links and images. A page whose base
    /// address, repeated for each of its links and images, would add more than 32 MiB keeps
    /// them as the page writes them.
    pub base_url: Option<String>,
    /// What to return. Markdown, links and images always come back, so naming them changes
    /// nothing; [`OutputFormat::Html`] and [`OutputFormat::RawHtml`] add to each web page.
    pub formats: Vec<OutputFormat>,
    /// Converts only a web page's main content, without menus, headers, footers and ads.
    /// `true` by default.
    pub only_main_content: bool,
    /// CSS selectors for the parts of a web page to convert, such as `article`,
    /// `#content > .post` or `div[data-role=body]:not(.ad)`. When any is set, they replace
    /// main-content detection. Any selector a browser's `querySelectorAll` accepts works,
    /// except pseudo-classes that depend on state, such as `:hover`, and `:is()`, `:where()`
    /// and `:has()`, whose cost a page could inflate. `<html>`, `<head>` and
    /// `<body>` are not elements here, so `main` matches where `body > main` does not.
    pub include_tags: Vec<String>,
    /// CSS selectors for parts of a web page to leave out, such as `.sidebar` or `nav`, in
    /// the same syntax as [`ParseOptions::include_tags`].
    pub exclude_tags: Vec<String>,
    /// Also splits the Markdown into [`Document::chunks`] of at most this many
    /// characters, starting a new chunk at every heading.
    pub chunk_chars: Option<usize>,
    /// How web pages write images into the Markdown. [`Images::Link`] by default.
    pub images: Images,
    /// Refuses with [`crate::ParseError::OutputTooLarge`] once the parsed document or the
    /// returned text would pass this many bytes, so one page cannot take more memory than the
    /// caller budgets for it.
    pub max_output_bytes: Option<usize>,
    /// Attribute values to read from a web page's converted content, such as every `href`
    /// that `a.download` matches. Each comes back in [`crate::Document::attributes`].
    pub attributes: Vec<AttributeQuery>,
    /// Stops the parse partway with [`crate::ParseError::Stopped`] once the caller calls
    /// [`Stop::stop`] on a clone of it.
    pub stop: Option<Stop>,
}

/// How web pages write images into the Markdown.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Deserialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
#[non_exhaustive]
pub enum Images {
    /// `![alt](address)` for images with an address. An inline `data:` image keeps only its
    /// alternative text.
    #[default]
    Link,
    /// Like [`Images::Link`], and inline `data:` images keep their data.
    Inline,
    /// No images: the Markdown and [`crate::Document::images`] leave them out.
    Omit,
}

/// An attribute to read from every element a CSS selector matches.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Deserialize))]
pub struct AttributeQuery {
    /// A selector in the syntax of [`ParseOptions::include_tags`].
    pub selector: String,
    pub attribute: String,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            pages: None,
            input_format: None,
            content_type: None,
            base_url: None,
            formats: Vec::new(),
            only_main_content: true,
            include_tags: Vec::new(),
            exclude_tags: Vec::new(),
            chunk_chars: None,
            images: Images::Link,
            max_output_bytes: None,
            attributes: Vec::new(),
            stop: None,
        }
    }
}

/// A result to return, by the name the Stophy API gives it. With the
/// `serialization` feature, it reads from that name: `"markdown"`, `"html"`, `"rawHtml"`,
/// `"links"`, `"images"` or `"pageReferences"`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Deserialize))]
#[cfg_attr(feature = "serialization", serde(rename_all = "camelCase"))]
#[non_exhaustive]
pub enum OutputFormat {
    /// [`Page::markdown`], always returned.
    Markdown,
    /// [`Page::html`]: each web page's converted content as cleaned HTML, semantic elements
    /// only, with links and images resolved.
    Html,
    /// [`Page::raw_html`]: each web page's HTML as it was sent, decoded to text.
    RawHtml,
    /// [`Document::links`], always returned.
    Links,
    /// [`Document::images`], always returned.
    Images,
    /// Collect the entire HTML page's links and images in [`crate::Document::page_references`].
    PageReferences,
}
