# stophy-parser

Documents into page-cited Markdown for AI tools: PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, web archives, and ZIP and tar archives. The Rust converter is compiled into the package: no models, no network, no Python dependencies.

```sh
pip install stophy-parser
```

```python
from stophy_parser import extract

document = extract("report.pdf")
for page in document.pages:
    print(f"page {page.number}\n{page.markdown}")
```

`extract` takes a path, or the document's bytes as `bytes`, `bytearray` or `memoryview`, and returns a `Document`. The format comes from the bytes, not the file name.

## Options

Every option is a keyword argument:

```python
from stophy_parser import Format, extract

extract("slides.pptx", pages=(2, 4))  # a one-based, inclusive range; pages=3 reads one page
extract("export.txt", format=Format.CSV)  # or format="csv": read as this format instead of detecting it
extract(
    "page.html",
    base_url="https://news.example/2024/03/rain",  # resolves relative links and images
    include=["article"],  # convert only these; replaces main-content detection
    exclude=[".newsletter", "aside"],  # leave these out
    cleaned_html=True,  # also fill page.html with semantic HTML
    chunk_chars=1500,  # also split the Markdown into cited chunks
)
extract("page.html", whole_page=True)  # the whole web page instead of only its main content
```

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`. CSV and TSV have no magic bytes, so pass `format` when you know a file is one.

## The result

Every result is a frozen dataclass, and the package ships its types (`py.typed`).

- `document.pages`: each `Page` has the `number` a reader sees (the PDF page, page break, slide or sheet), its `markdown`, its `html` when `cleaned_html` asks for it, and `ocr`. A scanned PDF page, one that draws images but no text, comes back empty with `page.ocr is Ocr.NEEDED`, so you can send just that page to OCR. `document.total_pages` counts every page, including those outside `pages`.
- `document.metadata`: title, description, language, author, published and modified dates, site name, canonical URL, preview image, favicon, keywords and every `<meta>` tag, from what the document says about itself.
- `document.links` and `document.images`: each address in the Markdown once, with its link text or alternative text.
- `document.outline`: every heading with its level and page.
- `document.chunks`, with `chunk_chars`: the Markdown in pieces for search and retrieval. Each starts at a heading or before the size limit, never splits a paragraph, table or code block, and names its first and last page and the headings it sits under.

## Errors

`extract` raises `ParserError`, a `ValueError`, when a document cannot be converted. The message says what went wrong, and `kind` says which of these it is:

| `kind` | Meaning |
|---|---|
| `invalid_page_range` | `pages` is empty or starts before page 1 |
| `page_out_of_range` | `pages` ends after the document's last page |
| `page_failed` | one PDF page could not be read |
| `protected` | the PDF needs a password or forbids text extraction |
| `too_large` | the document exceeds the size, nesting or decompression limits for safe extraction |
| `invalid_selector` | a selector in `include` or `exclude` is not supported |
| `unreadable` | the bytes are not a readable document of their format |

```python
from stophy_parser import ParserError, extract

try:
    document = extract(upload)
except ParserError as error:
    if error.kind == "too_large":
        ...
```

Every document is untrusted: memory, nesting and decompressed size are bounded, so a hostile file raises an error instead of exhausting the machine. An unknown `format` name raises a plain `ValueError`.

## Threads

`extract` releases the GIL while it converts, so threads convert documents in parallel. PDF pages also convert in parallel within one call.

## Build from source

The wheels are abi3, for CPython 3.9 and later. To build one, install Rust and [maturin](https://www.maturin.rs), then from a checkout of [the repository](https://github.com/stophydotdev/parser):

```sh
maturin build --release --locked --manifest-path bindings/python/Cargo.toml --out dist
pip install dist/stophy_parser-*.whl
```

The tests run against the installed package:

```sh
pip install pytest mypy
pytest bindings/python/tests
(cd bindings/python && mypy python tests && python -m mypy.stubtest stophy_parser._native)
```

## License

MIT
