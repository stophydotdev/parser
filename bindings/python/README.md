# stophy-parser

[![PyPI](https://img.shields.io/pypi/v/stophy-parser)](https://pypi.org/project/stophy-parser/) [![Python 3.9+](https://img.shields.io/badge/python-3.9%2B-blue)](https://pypi.org/project/stophy-parser/) [![MIT license](https://img.shields.io/badge/license-MIT-blue)](https://github.com/stophydotdev/parser/blob/main/LICENSE)

Converts documents to Markdown for AI tools, one numbered page at a time. It is a Rust library in a Python package, with no models, no network and no Python dependencies.

- **Answers you can cite.** Every page, heading and chunk carries its page number.
- **First on two public benchmarks.** 0.928 on 200 PDFs, against 0.907 for the next engine. F1 0.976 on 181 web pages, against 0.970.
- **Uses every core.** `parse` releases the GIL, so threads convert documents side by side.
- **Says what it could not read.** Scanned pages and JavaScript apps come back marked, so you send only those to OCR or a browser.
- **Made for files you do not trust.** Memory, nesting and unpacked size are bounded.

![Overall score of 13 engines on 200 PDFs: parser 0.928, opendataloader hybrid 0.907, nutrient 0.885, docling 0.882, marker 0.867](https://raw.githubusercontent.com/stophydotdev/parser/main/assets/pdf-benchmark-light.svg)

[Benchmarks](https://github.com/stophydotdev/parser/blob/main/docs/benchmarks.md) has every number, how we measured it and where we lose.

## Quick start

```bash
pip install stophy-parser
```

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

`parse` takes a path, or the document as `bytes`, `bytearray` or `memoryview`, and finds the format from the bytes.

**Coming from MarkItDown, Docling, PyMuPDF4LLM or Trafilatura?** [Switching](https://github.com/stophydotdev/parser/blob/main/docs/switching.md) shows the call that replaces yours, and what behaves differently.

## What it reads

PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives. [Formats](https://github.com/stophydotdev/parser/blob/main/docs/guide/formats.md) lists what one page is in each.

## Examples

### Reading a web page

Pass the HTML as `bytes`, because a `str` is read as a path:

```python
article = parse(
    html,
    base_url="https://example.org/article",
    exclude_tags=[".newsletter", "aside"],
)
print(article.metadata.title, article.pages[0].markdown)
```

### Chunks for retrieval

```python
for chunk in parse("handbook.pdf", chunk_chars=1500).chunks:
    print(chunk.first_page, chunk.last_page, chunk.headings)
```

### Finding the pages that need OCR

```python
from stophy_parser import Ocr

scanned = [page.number for page in parse("scan.pdf").pages if page.ocr == Ocr.NEEDED]
```

A web page that is a JavaScript application has `page.render == Render.NEEDED`.

### Counting pages without converting them

```python
from stophy_parser import page_count

page_count("report.pdf")
```

### Converting many documents

```python
from concurrent.futures import ThreadPoolExecutor

with ThreadPoolExecutor() as pool:
    documents = list(pool.map(parse, ["a.pdf", "b.docx", "c.xlsx"]))
```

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

## Other functions

| Function | Returns |
|---|---|
| `page_count(data, input_format=None)` | The number `parse` reports as `total_pages`, reading as little as the format allows |
| `page_links(data, base_url=None)` | Every link on a web page, not only those in the main content: resolved, without fragments, each once |
| `page_images(data, base_url=None)` | Every image address on a web page, resolved, each once |

## Errors

`parse` raises `ParseError`, a `ValueError`, when it cannot convert a document:

```python
from stophy_parser import ParseError

try:
    parse("slides.pptx", pages=9)
except ParseError as error:
    print(error.kind, error)
```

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

An unknown format name raises a plain `ValueError`.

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

## Documentation

- [Pages](https://github.com/stophydotdev/parser/blob/main/docs/guide/pages.md): page ranges, counting pages, the outline
- [The Markdown you get](https://github.com/stophydotdev/parser/blob/main/docs/guide/output.md): how tables, lists, notes and images are written
- [Web pages](https://github.com/stophydotdev/parser/blob/main/docs/guide/web-pages.md): main content, CSS selectors, links, metadata, feeds and sitemaps
- [Chunks for retrieval](https://github.com/stophydotdev/parser/blob/main/docs/guide/chunks.md): pieces that name their pages and headings
- [Scans and JavaScript pages](https://github.com/stophydotdev/parser/blob/main/docs/guide/scans.md): finding what needs OCR or a browser
- [Formats](https://github.com/stophydotdev/parser/blob/main/docs/guide/formats.md): every format, what one page is, archives, CSV
- [Many documents](https://github.com/stophydotdev/parser/blob/main/docs/guide/many-documents.md): threads, workers, deadlines
- [Untrusted files](https://github.com/stophydotdev/parser/blob/main/docs/guide/untrusted-files.md): limits, and what they do not cover
- [Errors](https://github.com/stophydotdev/parser/blob/main/docs/guide/errors.md): what can fail, and what to do
- [Switching](https://github.com/stophydotdev/parser/blob/main/docs/switching.md) from another converter
- [Benchmarks](https://github.com/stophydotdev/parser/blob/main/docs/benchmarks.md): every number, how we measured it and where we lose
- [llms-full.txt](https://raw.githubusercontent.com/stophydotdev/parser/main/llms-full.txt): all of it in one file, for AI tools
- The other packages: [TypeScript](https://github.com/stophydotdev/parser/blob/main/bindings/wasm/README.md), [Rust](https://docs.rs/stophy-parser) and the [command line](https://github.com/stophydotdev/parser/blob/main/cli/README.md)

Python 3.9 or later. There are wheels for Linux on x86_64 and aarch64, macOS on x86_64 and arm64, and Windows on x64. Elsewhere pip builds from source, which needs Rust.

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

MIT. The Stophy name and logo are covered by [TRADEMARK.md](https://github.com/stophydotdev/parser/blob/main/TRADEMARK.md).
