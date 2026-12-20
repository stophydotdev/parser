# stophy-parser

[![PyPI](https://img.shields.io/pypi/v/stophy-parser.svg)](https://pypi.org/project/stophy-parser/)
[![checks](https://github.com/stophydotdev/parser/actions/workflows/checks.yml/badge.svg)](https://github.com/stophydotdev/parser/actions/workflows/checks.yml)
[![MIT licensed](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/stophydotdev/parser/blob/main/LICENSE)

Documents into page-numbered Markdown an AI tool can cite. It is the Rust [parser](https://github.com/stophydotdev/parser) library built into a Python package, with no models, no network and no Python dependencies.

```sh
pip install stophy-parser
```

CPython 3.9 or later. Wheels cover Linux on x86_64 and aarch64, macOS on x86_64 and arm64, and Windows on x64; elsewhere pip builds from source and needs a Rust toolchain. The package is typed.

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

`parse` takes a path, or the bytes as `bytes`, `bytearray` or `memoryview`, and finds the format from the bytes: PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives. It releases the GIL while it converts, so threads can convert documents at the same time.

## Read a web page

Pass HTML as bytes, because `parse` reads a `str` as a path.

```python
article = parse(
    html_bytes,
    base_url="https://example.org/article",
    exclude_tags=[".newsletter", "aside"],
    formats=["html"],
)
print(article.metadata.title, article.pages[0].markdown)
```

## Chunk for retrieval

```python
for chunk in parse("handbook.pdf", chunk_chars=1500).chunks:
    print(chunk.first_page, chunk.last_page, chunk.headings)
```

## Find the pages that need OCR

```python
from stophy_parser import Ocr, parse

scanned = [page.number for page in parse("scan.pdf").pages if page.ocr == Ocr.NEEDED]
```

A web page that is a JavaScript application has `page.render == Render.NEEDED`.

## Price a job first

```python
from stophy_parser import page_count

page_count("report.pdf")  # without converting any page
```

## Errors

`parse` raises `ParseError`, a subclass of `ValueError`, when it cannot convert a document. Its message says why, and its `kind` is one of these:

| `kind` | Cause |
|---|---|
| `invalid_page_range` | `pages` is empty or starts before page 1 |
| `page_out_of_range` | `pages` starts after the last page |
| `page_failed` | one PDF page could not be read |
| `protected` | the PDF or Office file needs a password or forbids text extraction |
| `legacy_office` | an old binary Word, Excel or PowerPoint file (`.doc`, `.xls`, `.ppt`); save it as `.docx`, `.xlsx` or `.pptx` |
| `too_large` | the document is over the size, nesting or decompression limits |
| `invalid_selector` | a selector in `include_tags`, `exclude_tags` or `attributes` is not supported |
| `output_too_large` | the parsed page or the returned text would pass `max_output_bytes` |
| `unreadable` | the bytes are not a readable document of their format |

```python
from stophy_parser import ParseError, parse

try:
    parse("slides.pptx", pages=9)
except ParseError as error:
    print(error.kind, error)
```

An unknown format name raises a plain `ValueError`.

## Options

All options are keyword arguments.

| Option | Type | Effect |
|---|---|---|
| `pages` | `tuple[int, int] \| int \| None` | Converts only this page range, or one page. Pages count from 1 and the range includes both ends. A range that runs past the last page stops there. |
| `input_format` | `Format \| str \| None` | Reads the bytes as this format instead of detecting it. Use it for CSV and TSV, which have no signature to detect. |
| `content_type` | `str \| None` | The `Content-Type` header the bytes came with, such as `text/html; charset=windows-1251`. It marks the bytes as a web page and names their character set. A raw HTTP response's own `Content-Type` wins. |
| `formats` | `Sequence[OutputFormat]` | `"html"` adds each HTML page as cleaned HTML in `page.html`. `"rawHtml"` adds the HTML as it came in, in `page.raw_html`. Markdown, links and images always come back. |
| `base_url` | `str \| None` | The page's address, used to resolve relative links and images. |
| `only_main_content` | `bool` | `True` by default, so an HTML page converts without its menus, headers and footers. `False` converts the whole page. |
| `include_tags` | `Sequence[str]` | CSS selectors for the parts of an HTML page to convert. They replace main-content detection. |
| `exclude_tags` | `Sequence[str]` | CSS selectors for parts of an HTML page to leave out. |
| `chunk_chars` | `int \| None` | Also returns `chunks` of at most this many characters. A table split across chunks repeats its header. |
| `images` | `"link" \| "inline" \| "omit"` | How web pages write images. `"link"`, the default, writes `![alt](address)` for images with an address. `"inline"` also keeps inline `data:` images. `"omit"` leaves images out. |
| `max_output_bytes` | `int \| None` | Raises `output_too_large` once the parsed page or the returned text would pass this many bytes. |
| `attributes` | `Sequence[tuple[str, str]]` | `(selector, attribute)` pairs, such as `("a.download", "href")`. Reads the attribute from every element the selector matches in the converted content, into `Document.attributes`. |

Selectors take any CSS selector a browser's `querySelectorAll` accepts, such as `div[data-role=body]:not(.ad)`, except pseudo-classes that depend on state, such as `:hover`, and `:is()`, `:where()` and `:has()`.

`page_links(data, base_url=None)` lists every link on a web page, not only those in the main content, for following links as a crawler does: resolved, without fragments, each once.

## Types

Results are frozen dataclasses, and the package ships type stubs.

```python
class Document:
    total_pages: int                # pages in the document, including pages outside `pages`
    pages: tuple[Page, ...]
    metadata: Metadata
    links: tuple[Link, ...]         # each address in the Markdown once
    images: tuple[Image, ...]       # each image address in the Markdown once
    outline: tuple[Heading, ...]
    chunks: tuple[Chunk, ...]       # empty unless `chunk_chars` is set
    attributes: tuple[Attributes, ...]  # one per `attributes` query
    entries: tuple[Entry, ...]      # the items of a feed or the addresses of a sitemap, up to 50,000
    truncated: bool                 # a limit, or an unreadable file in an archive, left part out

class Page:
    number: int                     # the PDF page, page break, slide or sheet, counting from 1
    markdown: str
    html: str | None                # set when `formats` has "html"
    raw_html: str | None            # set when `formats` has "rawHtml"
    ocr: Ocr                        # Ocr.NEEDED for a scanned PDF page, even one whose only text is a page number
    render: Render                  # Render.NEEDED for a web page that needs a browser

class Metadata:
    title: str | None
    description: str | None
    language: str | None
    author: str | None
    published: str | None
    modified: str | None
    site_name: str | None
    canonical_url: str | None
    image: str | None
    favicon: str | None
    keywords: tuple[str, ...]
    tags: tuple[MetaTag, ...]       # every <meta> tag of an HTML page, as MetaTag(name, content)

class Link:    url: str; text: str
class Image:   url: str; alt: str
class Heading: level: int; text: str; page: int
class Chunk:   text: str; first_page: int; last_page: int; headings: tuple[str, ...]
class Entry:   url: str; title: str | None; updated: str | None; is_sitemap: bool
```

`Format` is a string enum of the readable formats, such as `Format.CSV`. `OutputFormat` is the type of the names in `formats`.

## Quality

On 200 PDFs of opendataloader-bench parser scores 0.928 overall, against 0.907 for the next engine, and on the 181 pages of the article extraction benchmark it scores F1 0.980, against 0.970. Both ran on parser 0.3.0 (commit `9dd4cf7`) on an Intel Core i5-10310U; tables and commands are in the [repository README](https://github.com/stophydotdev/parser#performance).

[Repository](https://github.com/stophydotdev/parser) · [Report a bad conversion](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml) · MIT licensed.
## Build from source

Install Rust and [maturin](https://www.maturin.rs). Then run these commands in a checkout of [the repository](https://github.com/stophydotdev/parser):

```sh
maturin build --release --locked --manifest-path bindings/python/Cargo.toml --out dist
pip install dist/stophy_parser-*.whl
pip install pytest mypy
pytest bindings/python/tests
(cd bindings/python && mypy python tests && python -m mypy.stubtest stophy_parser._native)
```

## License

MIT
