from __future__ import annotations

import json
from dataclasses import dataclass
from enum import Enum
from typing import Any


class Ocr(str, Enum):
    """Whether a page needs optical character recognition (OCR) to be read, judged from what
    the page draws. Only PDF pages are judged; every other page is `NOT_NEEDED`."""

    NOT_NEEDED = "notNeeded"
    """The Markdown holds the page's text, or the page draws neither text nor images."""
    NEEDED = "needed"
    """The page is a scan. Either it draws no text, but images that cover a tenth of it or
    more, and its Markdown is empty; or one image covers at least 65% of it and its only text
    is a short header, footer or page number in the top or bottom 12%, which its Markdown
    holds. OCR of the images reads the rest."""


class Render(str, Enum):
    """Whether a web page needs a browser to show its content, judged from its HTML. Every
    other page is `NOT_NEEDED`."""

    NOT_NEEDED = "notNeeded"
    """The Markdown holds what the page shows, or the page shows nothing either way."""
    NEEDED = "needed"
    """The page has scripts but no readable text outside them, beyond a "Loading..." notice:
    a JavaScript application that builds its content in the browser."""


@dataclass(frozen=True)
class Page:
    """One page of Markdown."""

    number: int
    """The number a reader sees: the PDF page, page break, slide or sheet, counting from 1."""
    markdown: str
    html: str | None
    """The web page as cleaned HTML, when `formats` has `"html"`."""
    raw_html: str | None
    """The web page's HTML as it was sent, when `formats` has `"rawHtml"`."""
    ocr: Ocr
    render: Render


@dataclass(frozen=True)
class MetaTag:
    name: str
    content: str


@dataclass(frozen=True)
class Metadata:
    """What a document says about itself: a web page's `<title>`, `<meta>` and `<link>` tags,
    the properties of Office and OpenDocument files, a PDF's information dictionary, or a
    feed's title. RTF, CSV and sitemaps have none."""

    title: str | None
    description: str | None
    language: str | None
    """The `lang` of the `<html>` element, such as `en` or `pt-BR`."""
    author: str | None
    published: str | None
    """When the document was first published, as the document writes it."""
    modified: str | None
    """When the document last changed, as the document writes it."""
    site_name: str | None
    canonical_url: str | None
    """The address the page names as its own, resolved against the base URL."""
    image: str | None
    """The preview image the page offers for sharing, resolved against the base URL."""
    favicon: str | None
    keywords: tuple[str, ...]
    tags: tuple[MetaTag, ...]
    """Every `<meta>` tag with content, keyed by its `name`, `property`, `itemprop` or
    `http-equiv`."""


@dataclass(frozen=True)
class Link:
    """A link in the converted content, once per address, in the order it first appears."""

    url: str
    """The address, resolved against the base URL."""
    text: str
    """The link's visible text, or the alternative text of the image it wraps."""


@dataclass(frozen=True)
class Image:
    """An image in the converted content, once per address, in the order it first appears.
    Embedded office images have no address and are left out, and so are inline `data:` images
    unless `images` is `"inline"`."""

    url: str
    alt: str


@dataclass(frozen=True)
class Attributes:
    """The values of one `attributes` query, in document order."""

    selector: str
    attribute: str
    values: tuple[str, ...]


@dataclass(frozen=True)
class Heading:
    """A heading of the converted Markdown and the page it is on."""

    level: int
    """1 for `#` through 6 for `######`."""
    text: str
    page: int


@dataclass(frozen=True)
class Chunk:
    """A piece of the Markdown sized for search and retrieval, with what to cite it by."""

    text: str
    first_page: int
    last_page: int
    headings: tuple[str, ...]
    """The headings the chunk sits under, outermost first."""


@dataclass(frozen=True)
class Entry:
    """An item a feed lists, an address a sitemap lists, or a sitemap a sitemap index lists."""

    url: str
    """The address as the document writes it: a feed item's link, or a sitemap's `<loc>`."""
    title: str | None
    """A feed item's title as plain text. Sitemaps give none."""
    updated: str | None
    """When the entry last changed, as the document writes it: an Atom entry's `updated`, an
    RSS item's `pubDate`, or a sitemap's `lastmod`."""
    is_sitemap: bool
    """Whether the address is another sitemap, as each entry of a sitemap index is."""


@dataclass(frozen=True)
class Document:
    """A converted document: its pages, what it says about itself, and what it points to."""

    total_pages: int
    """Every page of the document, including those outside the requested `pages`."""
    pages: tuple[Page, ...]
    metadata: Metadata
    links: tuple[Link, ...]
    """Links in the converted content, each address once."""
    images: tuple[Image, ...]
    """Images with an address in the converted content, each address once."""
    outline: tuple[Heading, ...]
    """Every heading of the Markdown with its page."""
    chunks: tuple[Chunk, ...]
    """The Markdown in pieces, when `chunk_chars` asks for them."""
    attributes: tuple[Attributes, ...]
    """Values read for `attributes`, one entry per query, in its order."""
    entries: tuple[Entry, ...]
    """The items of a feed, or the addresses of a sitemap or sitemap index, up to 50,000."""
    truncated: bool
    """Whether a limit left part of the document out, such as files past the 10,000th in an
    archive. Pages outside the requested `pages` do not count."""


def document_from_json(text: str) -> Document:
    document = json.loads(text)
    return Document(
        total_pages=document["totalPages"],
        pages=tuple(
            Page(
                number=page["number"],
                markdown=page["markdown"],
                html=page.get("html"),
                raw_html=page.get("rawHtml"),
                ocr=Ocr(page.get("ocr", Ocr.NOT_NEEDED.value)),
                render=Render(page.get("render", Render.NOT_NEEDED.value)),
            )
            for page in document["pages"]
        ),
        metadata=_metadata(document["metadata"]),
        links=tuple(Link(url=link["url"], text=link["text"]) for link in document["links"]),
        images=tuple(Image(url=image["url"], alt=image["alt"]) for image in document["images"]),
        outline=tuple(
            Heading(level=heading["level"], text=heading["text"], page=heading["page"])
            for heading in document["outline"]
        ),
        chunks=tuple(
            Chunk(
                text=chunk["text"],
                first_page=chunk["firstPage"],
                last_page=chunk["lastPage"],
                headings=tuple(chunk["headings"]),
            )
            for chunk in document.get("chunks", ())
        ),
        attributes=tuple(
            Attributes(
                selector=found["selector"],
                attribute=found["attribute"],
                values=tuple(found["values"]),
            )
            for found in document.get("attributes", ())
        ),
        entries=tuple(
            Entry(
                url=entry["url"],
                title=entry.get("title"),
                updated=entry.get("updated"),
                is_sitemap=entry["isSitemap"],
            )
            for entry in document.get("entries", ())
        ),
        truncated=document.get("truncated", False),
    )


def _metadata(metadata: dict[str, Any]) -> Metadata:
    return Metadata(
        title=metadata.get("title"),
        description=metadata.get("description"),
        language=metadata.get("language"),
        author=metadata.get("author"),
        published=metadata.get("published"),
        modified=metadata.get("modified"),
        site_name=metadata.get("siteName"),
        canonical_url=metadata.get("canonicalUrl"),
        image=metadata.get("image"),
        favicon=metadata.get("favicon"),
        keywords=tuple(metadata.get("keywords", ())),
        tags=tuple(
            MetaTag(name=tag["name"], content=tag["content"]) for tag in metadata.get("tags", ())
        ),
    )
