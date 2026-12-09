<h1 align="center">stophy-parser</h1>

<p align="center"><b>Turn any document into Markdown that AI tools can cite by page, from Python.</b></p>

`stophy-parser` reads a PDF, web page, Office file, ebook or archive and returns clean Markdown for each page, with the page number a reader sees. It is the Rust [parser](https://github.com/stophydotdev/parser) library built into the package, so it needs no models, no network and no other Python packages.

```bash
pip install stophy-parser
python -c "from stophy_parser import parse; print(parse('report.pdf').pages[0].markdown)"
```

- **Page numbers kept.** Every page comes back with its PDF page, slide, sheet or page-break number.
- **One call for every format.** PDF, HTML, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, JSON, XML, notebooks, subtitles, and ZIP, tar and web archives. The format comes from the bytes.
- **Threads run in parallel.** `parse` releases the GIL while it converts, so several threads convert documents at the same time.
- **Typed.** Results are frozen dataclasses, and the package ships type stubs.

It needs CPython 3.9 or later. Wheels are built for Linux on x86_64 and aarch64, macOS on x86_64 and arm64, and Windows on x64. On other platforms pip builds from source, which needs a Rust toolchain. Benchmarks are in [the repository](https://github.com/stophydotdev/parser/blob/main/bench/README.md).

## Convert a document

`parse` takes a path, or the document's bytes as `bytes`, `bytearray` or `memoryview`. Pass `pages` for a range, or one number for one page.

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
print(document.total_pages, document.metadata.title)
```

## Read a web page

Pass HTML as bytes, because `parse` reads a `str` as a path. By default it keeps the article and drops the menus, headers and footers.

```python
document = parse(
    html_bytes,
    base_url="https://example.org/article",
    exclude_tags=[".newsletter"],
    formats=["markdown", "html", "rawHtml"],
)
page = document.pages[0]
print(page.markdown, page.html, page.raw_html)
print([link.url for link in document.links])
```

Set `only_main_content=False` to convert the whole page, or `include_tags=["article"]` to choose the parts yourself.

## Chunk for retrieval

Each chunk starts at a heading, stays under `chunk_chars`, and names its first page, last page and the headings above it. A table split across chunks repeats its header.

```python
document = parse("handbook.pdf", chunk_chars=1500)
for chunk in document.chunks:
    print(chunk.first_page, chunk.last_page, chunk.headings, chunk.text[:80])
```

## Find scanned pages

A scanned PDF page has images but no text. `parse` returns it empty and marks it, so you send only those pages to OCR.

```python
from stophy_parser import Ocr, parse

scanned = [page.number for page in parse("contract.pdf").pages if page.ocr is Ocr.NEEDED]
```

## Handle errors

`parse` raises `ParseError`, a subclass of `ValueError`, when it cannot convert a document. Its `kind` says why.

```python
from stophy_parser import ParseError, parse

try:
    parse(upload)
except ParseError as error:
    if error.kind == "too_large":
        ...
```

| `kind` | Cause |
|---|---|
| `invalid_page_range` | `pages` is empty or starts before page 1 |
| `page_out_of_range` | `pages` ends after the last page |
| `page_failed` | one PDF page could not be read |
| `protected` | the PDF needs a password or forbids text extraction |
| `too_large` | the document is over the size, nesting or decompression limits |
| `invalid_selector` | a selector in `include_tags` or `exclude_tags` is not supported |
| `unreadable` | the bytes are not a readable document of their format |

An unknown format name raises a plain `ValueError`.

## Options

All options are keyword arguments.

| Option | Type | Effect |
|---|---|---|
| `pages` | `tuple[int, int] \| int \| None` | Converts only this page range, or one page. Pages count from 1 and the range includes both ends. |
| `input_format` | `Format \| str \| None` | Reads the bytes as this format instead of detecting it. Use it for CSV and TSV, which have no signature to detect. |
| `formats` | `Sequence[OutputFormat]` | `"html"` adds each HTML page as cleaned HTML in `page.html`. `"rawHtml"` adds the HTML as it came in, in `page.raw_html`. Markdown, links and images always come back. |
| `base_url` | `str \| None` | The page's address, used to resolve relative links and images. |
| `only_main_content` | `bool` | `True` by default, so an HTML page converts without its menus, headers and footers. `False` converts the whole page. |
| `include_tags` | `Sequence[str]` | CSS selectors for the parts of an HTML page to convert. They replace main-content detection. |
| `exclude_tags` | `Sequence[str]` | CSS selectors for parts of an HTML page to leave out. |
| `chunk_chars` | `int \| None` | Also returns `chunks` of at most this many characters. |

Selectors accept element names, `*`, `#id` and `.class`, joined by spaces and `>`.

## Types

```python
class Document:
    total_pages: int                # pages in the document, including pages outside `pages`
    pages: tuple[Page, ...]
    metadata: Metadata
    links: tuple[Link, ...]         # each address in the Markdown once
    images: tuple[Image, ...]       # each image address in the Markdown once
    outline: tuple[Heading, ...]
    chunks: tuple[Chunk, ...]       # empty unless `chunk_chars` is set

class Page:
    number: int                     # the PDF page, page break, slide or sheet, counting from 1
    markdown: str
    html: str | None                # set when `formats` has "html"
    raw_html: str | None            # set when `formats` has "rawHtml"
    ocr: Ocr                        # Ocr.NEEDED for a scanned PDF page, else Ocr.NOT_NEEDED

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
```

`Format` is a string enum of the readable formats, such as `Format.CSV`. `OutputFormat` is the type of the names in `formats`.

## Build from source

Install Rust and [maturin](https://www.maturin.rs). Then run these commands in a checkout of [the repository](https://github.com/stophydotdev/parser):

```bash
maturin build --release --locked --manifest-path bindings/python/Cargo.toml --out dist
pip install dist/stophy_parser-*.whl
pip install pytest mypy
pytest bindings/python/tests
(cd bindings/python && mypy python tests && python -m mypy.stubtest stophy_parser._native)
```

## License

MIT
