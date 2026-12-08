"""Documents into page-cited Markdown for AI tools.

`extract` reads PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB,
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
    Chunk,
    Document,
    Heading,
    Image,
    Link,
    Metadata,
    MetaTag,
    Ocr,
    Page,
    document_from_json,
)

__all__ = [
    "Chunk",
    "Document",
    "ErrorKind",
    "Format",
    "Heading",
    "Image",
    "Link",
    "MetaTag",
    "Metadata",
    "Ocr",
    "Page",
    "ParserError",
    "extract",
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


ErrorKind = Literal[
    "invalid_page_range",
    "page_out_of_range",
    "page_failed",
    "protected",
    "too_large",
    "invalid_selector",
    "unreadable",
]


class ParserError(ValueError):
    """A document that could not be converted. The message says what went wrong; `kind` says
    which of these it is:

    - `invalid_page_range`: `pages` is empty or starts before page 1.
    - `page_out_of_range`: `pages` ends after the document's last page.
    - `page_failed`: one PDF page could not be read.
    - `protected`: the PDF needs a password or forbids text extraction.
    - `too_large`: the document exceeds the size, nesting or decompression limits for safe
      extraction.
    - `invalid_selector`: a selector in `include` or `exclude` is not supported.
    - `unreadable`: the bytes are not a readable document of their format.
    """

    kind: ErrorKind

    def __init__(self, kind: ErrorKind, message: str) -> None:
        super().__init__(message)
        self.kind = kind

    def __reduce__(self) -> tuple[type[ParserError], tuple[ErrorKind, str]]:
        return (type(self), (self.kind, str(self)))


def extract(
    data: bytes | bytearray | memoryview | str | os.PathLike[str],
    *,
    pages: tuple[int, int] | int | None = None,
    format: Format | str | None = None,
    base_url: str | None = None,
    whole_page: bool = False,
    include: Sequence[str] = (),
    exclude: Sequence[str] = (),
    cleaned_html: bool = False,
    chunk_chars: int | None = None,
) -> Document:
    """Converts a document to Markdown, one page at a time.

    `data` is the document's bytes, or a path to read them from. Every other argument is
    optional:

    - `pages`: a one-based, inclusive range such as `(2, 4)`, or one page number.
    - `format`: reads the bytes as this format, such as `"csv"`, instead of detecting it.
    - `base_url`: the web page's address, used to resolve relative links and images.
    - `whole_page`: converts the whole web page instead of only its main content.
    - `include`: CSS selectors for the parts of a web page to convert, such as `article`.
      They replace main-content detection.
    - `exclude`: CSS selectors for parts of a web page to leave out, such as `.sidebar`.
    - `cleaned_html`: also fills each web page's `Page.html` with semantic HTML.
    - `chunk_chars`: also splits the Markdown into `Document.chunks` of at most about this many
      characters, starting a new chunk at every heading.

    Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`. Raises
    `ParserError` when the document cannot be converted, and `ValueError` for an unknown
    format name. Runs without holding the GIL, so threads convert documents in parallel.
    """
    if isinstance(data, (str, os.PathLike)):
        data = Path(data).read_bytes()
    if isinstance(pages, int):
        pages = (pages, pages)
    return document_from_json(
        _native.extract(
            bytes(data),
            pages=pages,
            format=None if format is None else Format(format).value,
            base_url=base_url,
            whole_page=whole_page,
            include=include,
            exclude=exclude,
            cleaned_html=cleaned_html,
            chunk_chars=chunk_chars,
        )
    )
