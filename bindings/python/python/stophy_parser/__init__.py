"""Documents into page-cited Markdown for AI tools.

`parse` reads PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB,
text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives. The format comes from the
bytes. Every page comes back with the number a reader sees, alongside the document's metadata,
links, images and outline.
"""

from __future__ import annotations

import os
from collections.abc import Sequence
from enum import Enum
from pathlib import Path
from typing import Literal

from . import _native
from ._document import (
    Attributes,
    Chunk,
    Document,
    Entry,
    Heading,
    Image,
    Link,
    Metadata,
    MetaTag,
    Ocr,
    Page,
    Render,
    document_from_json,
)

__all__ = [
    "Attributes",
    "Chunk",
    "Document",
    "Entry",
    "ErrorKind",
    "Format",
    "Heading",
    "Image",
    "Images",
    "Link",
    "MetaTag",
    "Metadata",
    "Ocr",
    "OutputFormat",
    "Page",
    "ParseError",
    "Render",
    "page_images",
    "page_links",
    "page_count",
    "parse",
]


class Format(str, Enum):
    """A document format, for reading bytes as that format instead of detecting it. CSV and
    TSV have no magic bytes, so callers that know the format should say so."""

    PDF = "pdf"
    PPTX = "pptx"
    XLSX = "xlsx"
    DOCX = "docx"
    CSV = "csv"
    TSV = "tsv"
    FEED = "feed"
    RTF = "rtf"
    ODT = "odt"
    ODS = "ods"
    ODP = "odp"
    HTML = "html"
    EPUB = "epub"
    TEXT = "text"
    MARKDOWN = "markdown"
    JSON = "json"
    XML = "xml"
    SUBTITLES = "subtitles"
    NOTEBOOK = "notebook"
    ZIP = "zip"
    WARC = "warc"
    MHTML = "mhtml"
    TAR = "tar"


OutputFormat = Literal["markdown", "html", "rawHtml", "links", "images"]
"""A result to return, by the name the Stophy API gives it."""

Images = Literal["link", "inline", "omit"]
"""How web pages write images into the Markdown: `"link"` writes `![alt](address)` for images
with an address, `"inline"` also keeps inline `data:` images, and `"omit"` leaves images out."""

ErrorKind = Literal[
    "invalid_page_range",
    "page_out_of_range",
    "page_failed",
    "protected",
    "legacy_office",
    "too_large",
    "invalid_selector",
    "output_too_large",
    "unreadable",
]


class ParseError(ValueError):
    """A document that could not be converted. The message says what went wrong; `kind` says
    which of these it is:

    - `invalid_page_range`: `pages` is empty or starts before page 1.
    - `page_out_of_range`: `pages` starts after the document's last page.
    - `page_failed`: one PDF page could not be read.
    - `protected`: the PDF or Office file needs a password or forbids text extraction.
    - `legacy_office`: the file is an old binary Word, Excel or PowerPoint file (`.doc`, `.xls`,
      `.ppt`), which converts once saved as `.docx`, `.xlsx` or `.pptx`.
    - `too_large`: the document exceeds the size, nesting or decompression limits for safe
      extraction.
    - `invalid_selector`: a selector in `include_tags`, `exclude_tags` or `attributes` is not
      supported.
    - `output_too_large`: the parsed page or the returned text would pass `max_output_bytes`.
    - `unreadable`: the bytes are not a readable document of their format.
    """

    kind: ErrorKind

    def __init__(self, kind: ErrorKind, message: str) -> None:
        super().__init__(message)
        self.kind = kind

    def __reduce__(self) -> tuple[type[ParseError], tuple[ErrorKind, str]]:
        return (type(self), (self.kind, str(self)))


def parse(
    data: bytes | bytearray | memoryview | str | os.PathLike[str],
    *,
    pages: tuple[int, int] | int | None = None,
    input_format: Format | str | None = None,
    content_type: str | None = None,
    base_url: str | None = None,
    formats: Sequence[OutputFormat] = (),
    only_main_content: bool = True,
    include_tags: Sequence[str] = (),
    exclude_tags: Sequence[str] = (),
    chunk_chars: int | None = None,
    images: Images = "link",
    max_output_bytes: int | None = None,
    attributes: Sequence[tuple[str, str]] = (),
) -> Document:
    """Converts a document to Markdown, one page at a time.

    `data` is the document's bytes, or a path to read them from. Every other argument is
    optional:

    - `pages`: a one-based, inclusive range such as `(2, 4)`, or one page number.
    - `input_format`: reads the bytes as this format, such as `"csv"`, instead of detecting it.
    - `content_type`: the `Content-Type` header the bytes came with, such as
      `"text/html; charset=windows-1251"`. It marks the bytes as a web page and names their
      character set. A raw HTTP response's own `Content-Type` wins.
    - `base_url`: the web page's address, used to resolve relative links and images.
    - `formats`: what to return, by the names the Stophy API uses. Markdown,
      links and images always come back; `"html"` fills each web page's `Page.html` with
      cleaned HTML, and `"rawHtml"` fills `Page.raw_html` with its HTML as it was sent.
    - `only_main_content`: `False` converts the whole web page instead of only its main content.
    - `include_tags`: CSS selectors for the parts of a web page to convert, such as `article`.
      They replace main-content detection.
    - `exclude_tags`: CSS selectors for parts of a web page to leave out, such as `.sidebar`.
    - `chunk_chars`: also splits the Markdown into `Document.chunks` of at most this many
      characters, starting a new chunk at every heading.
    - `images`: how web pages write images: `"link"` (the default), `"inline"` to keep
      inline `data:` images, or `"omit"` to leave images out.
    - `max_output_bytes`: refuses with `output_too_large` once the parsed page or the returned
      text would pass this many bytes.
    - `attributes`: `(selector, attribute)` pairs to read from a web page's converted content,
      such as `("a.download", "href")`. Each comes back in `Document.attributes`.

    Selectors take any CSS selector a browser's `querySelectorAll` accepts, except
    pseudo-classes that depend on state, such as `:hover`, and `:is()`, `:where()` and `:has()`.
    Raises
    `ParseError` when the document cannot be converted, and `ValueError` for an unknown
    format or output format name. Runs without holding the GIL, so threads convert documents in parallel.
    """
    if isinstance(data, (str, os.PathLike)):
        data = Path(data).read_bytes()
    if isinstance(pages, int):
        pages = (pages, pages)
    return document_from_json(
        _native.parse(
            bytes(data),
            pages=pages,
            input_format=None if input_format is None else Format(input_format).value,
            content_type=content_type,
            base_url=base_url,
            formats=formats,
            only_main_content=only_main_content,
            include_tags=include_tags,
            exclude_tags=exclude_tags,
            chunk_chars=chunk_chars,
            images=images,
            max_output_bytes=max_output_bytes,
            attributes=[(selector, attribute) for selector, attribute in attributes],
        )
    )


def page_links(
    data: bytes | bytearray | memoryview | str | os.PathLike[str],
    *,
    base_url: str | None = None,
) -> list[str]:
    """Every `<a href>` and `<area href>` on a web page, for following links as a crawler does,
    whether or not they are in the main content. Each comes back once, in page order, resolved
    against the page's `<base href>` and then `base_url`, without its `#fragment`. Jumps within
    the page and `javascript:` links are left out."""
    if isinstance(data, (str, os.PathLike)):
        data = Path(data).read_bytes()
    return _native.page_links(bytes(data), base_url=base_url)


def page_images(
    data: bytes | bytearray | memoryview | str | os.PathLike[str],
    *,
    base_url: str | None = None,
) -> list[str]:
    """Every image on a web page, whether or not it is in the main content: the source the
    Markdown would use (the widest `srcset` candidate, then a lazy-loading `data-src`, then
    `src`). Each comes back once, in page order, resolved like `page_links`. Inline `data:`
    images are left out."""
    if isinstance(data, (str, os.PathLike)):
        data = Path(data).read_bytes()
    return _native.page_images(bytes(data), base_url=base_url)


def page_count(
    data: bytes | bytearray | memoryview | str | os.PathLike[str],
    *,
    input_format: Format | str | None = None,
) -> int:
    """The number of pages `parse` reports as `Document.total_pages`, found with as little work
    as the format allows, such as to price a job before converting it.

    A PDF counts the pages of its page tree, a PowerPoint presentation its slides, and an Excel
    workbook its visible sheets, without reading any page. Web pages, feeds, text, JSON, XML,
    subtitles and notebooks are one page; feeds and notebooks are read to check them. Word, OpenDocument, RTF, CSV, EPUB and archives are
    read to find where their pages break, converting only the first page. Raises `ParseError`
    as `parse` does.
    """
    if isinstance(data, (str, os.PathLike)):
        data = Path(data).read_bytes()
    return _native.page_count(
        bytes(data),
        input_format=None if input_format is None else Format(input_format).value,
    )
