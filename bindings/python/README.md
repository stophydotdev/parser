# stophy-parser

Documents into page-cited Markdown for AI tools, from Python. The Rust [parser](https://github.com/stophydotdev/parser) compiled into the package with PyO3: one `extract` call reads PDF, HTML, Office, OpenDocument, EPUB, archives and more, with no models, no network and no Python dependencies.

## Features

- **Every format, one call:** PDF, HTML and HTTP responses, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, RSS/Atom/sitemaps, EPUB, text, Markdown, JSON, XML, subtitles, notebooks, ZIP, tar and gzip, WARC and MHTML. The format comes from the bytes, not the file name.
- **Cites its pages:** every page keeps the number a reader sees (PDF page, page break, slide, sheet), so an AI tool can quote page 14 and be right.
- **Ready for retrieval:** metadata, links, images, a heading outline, and cited chunks that never split a paragraph, table or code block.
- **Scanned pages flagged:** a PDF page with images but no text comes back with `page.ocr is Ocr.NEEDED`, so only that page goes to OCR.
- **Parallel:** `extract` releases the GIL while it converts, so threads convert documents at the same time; PDF pages also convert in parallel within one call.
- **Typed and safe:** frozen dataclasses with type stubs (`py.typed`); memory, nesting and decompressed size are bounded, so a hostile file raises an error instead of exhausting the machine.

## Benchmark

| Benchmark | stophy-parser | Next best |
|---|---:|---:|
| PDF, [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) (200 PDFs), overall | **0.928** | 0.907 (opendataloader hybrid) |
| PDF tables (TEDS) | 0.927 | **0.928** (opendataloader hybrid) |
| HTML to Markdown, main-content extraction, [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark) (181 pages), F1 | **0.980** | 0.970 (rs-trafilatura) |

The package runs the same Rust code the scores were measured on. Method and every engine's scores: [the repository README](https://github.com/stophydotdev/parser#benchmarks).

## Install

```sh
pip install stophy-parser
```

Prebuilt abi3 wheels cover CPython 3.9 and later on:

| Platform | Architectures |
|---|---|
| Linux (manylinux) | x86_64, aarch64 |
| macOS | x86_64, arm64 |
| Windows | x64 |

Elsewhere pip builds from the source distribution, which needs a Rust toolchain.

## Usage

```python
from stophy_parser import Format, Ocr, ParserError, extract

# A path, or the document's bytes (bytes, bytearray or memoryview).
document = extract("report.pdf")
document.total_pages                  # 14
document.pages[0].number              # 1
document.pages[0].markdown            # "# Annual report\n\nRevenue grew…"
document.metadata.title               # "Annual report 2025"
document.outline[1]                   # Heading(level=2, text='Results', page=3)
[p.number for p in document.pages if p.ocr is Ocr.NEEDED]   # [9]: send these to OCR

# Pages: a one-based, inclusive range, or one page.
extract("slides.pptx", pages=(2, 4))
extract("slides.pptx", pages=3)

# A format the bytes cannot show. CSV and TSV have no magic bytes.
extract("export.txt", format=Format.CSV)   # or format="csv"

# HTML: pass it as bytes, since a str is read as a path.
article = extract(
    html_bytes,
    base_url="https://news.example/a",   # resolves relative links and images
    exclude=[".newsletter", "aside"],    # leaves these out
    chunk_chars=1500,                    # also returns cited chunks
)
article.metadata.author                  # "Ana Diaz"
article.links[0]                         # Link(url='https://news.example/rules', text='watering limits')
article.chunks[0].headings               # ('Rain returns to the valley',)

# Errors carry a kind to act on.
try:
    extract("slides.pptx", pages=9)
except ParserError as error:
    error.kind                           # "page_out_of_range"
    str(error)                           # "page 9 is outside a document with 6 pages"
```

## API reference

| Function | Description |
|---|---|
| `extract(data, *, pages=None, format=None, base_url=None, whole_page=False, include=(), exclude=(), cleaned_html=False, chunk_chars=None) -> Document` | Converts a document to Markdown, one page at a time. `data` is a path (`str` or `os.PathLike`) or the document's bytes. |

| Keyword | Type | What it does |
|---|---|---|
| `pages` | `tuple[int, int] \| int \| None` | Converts only this one-based, inclusive range, or one page. `total_pages` still counts every page. |
| `format` | `Format \| str \| None` | Reads the bytes as this format instead of detecting it. |
| `base_url` | `str \| None` | The web page's address, used to resolve relative links and images. |
| `whole_page` | `bool` | Converts the whole HTML page instead of only its main content. |
| `include` | `Sequence[str]` | CSS selectors for the parts of an HTML page to convert; replaces main-content detection. |
| `exclude` | `Sequence[str]` | CSS selectors for parts of an HTML page to leave out. |
| `cleaned_html` | `bool` | Also fills each HTML page's `Page.html` with semantic HTML. |
| `chunk_chars` | `int \| None` | Also splits the Markdown into `Document.chunks` of at most about this many characters. |

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`.

## Errors

`extract` raises `ParserError`, a `ValueError`, when a document cannot be converted. Its message says what went wrong, and `kind` says which of these it is:

| `kind` | Meaning |
|---|---|
| `invalid_page_range` | `pages` is empty or starts before page 1 |
| `page_out_of_range` | `pages` ends after the document's last page |
| `page_failed` | one PDF page could not be read |
| `protected` | the PDF needs a password or forbids text extraction |
| `too_large` | the document exceeds the size, nesting or decompression limits |
| `invalid_selector` | a selector in `include` or `exclude` is not supported |
| `unreadable` | the bytes are not a readable document of their format |

An unknown `format` name raises a plain `ValueError`.

## Types

Every result is a frozen dataclass; the package ships its types (`py.typed`).

```python
class Document:
    total_pages: int                # every page, including those outside `pages`
    pages: tuple[Page, ...]
    metadata: Metadata
    links: tuple[Link, ...]         # each address in the Markdown once
    images: tuple[Image, ...]       # images with an address, each once
    outline: tuple[Heading, ...]    # every heading with its page
    chunks: tuple[Chunk, ...]       # filled when `chunk_chars` asks for them

class Page:
    number: int                     # the number a reader sees: PDF page, page break, slide, sheet
    markdown: str
    html: str | None                # when `cleaned_html` asks for it
    ocr: Ocr                        # Ocr.NEEDED for a scanned page, else Ocr.NOT_NEEDED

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
    tags: tuple[MetaTag, ...]       # every <meta> tag of an HTML page: MetaTag(name, content)

class Link:    url: str; text: str
class Image:   url: str; alt: str
class Heading: level: int; text: str; page: int       # level 1 for `#` through 6
class Chunk:   text: str; first_page: int; last_page: int; headings: tuple[str, ...]

class Format(str, Enum):  # PDF, DOCX, XLSX, PPTX, ODT, ODS, ODP, RTF, CSV, TSV, FEED, HTML, EPUB,
    ...                   # TEXT, MARKDOWN, JSON, XML, SUBTITLES, NOTEBOOK, ZIP, TAR, WARC, MHTML
```

## Build from source

Install Rust and [maturin](https://www.maturin.rs), then from a checkout of [the repository](https://github.com/stophydotdev/parser):

```sh
maturin build --release --locked --manifest-path bindings/python/Cargo.toml --out dist
pip install dist/stophy_parser-*.whl
pip install pytest mypy
pytest bindings/python/tests
(cd bindings/python && mypy python tests && python -m mypy.stubtest stophy_parser._native)
```

## License

MIT
