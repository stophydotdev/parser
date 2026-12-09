<h1 align="center">parser</h1>

<p align="center">
  <strong>Documents into page-cited Markdown for AI tools.</strong><br>
  PDF, HTML, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, web archives, and ZIP and tar archives. Rust, no models, no network.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT"></a>
  <img src="https://img.shields.io/badge/status-pre--release-orange" alt="pre-release">
  <img src="https://img.shields.io/badge/opendataloader--bench-%231%20%C2%B7%200.928-2ea44f" alt="#1 on opendataloader-bench">
</p>

---

- **Most accurate on PDF and HTML.** Overall 0.928 on [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), the highest of 14 engines, ahead of tools that run machine-learning layout models; F1 0.980 on the article extraction benchmark, ahead of Trafilatura and Readability.
- **Fast without a GPU.** 3.2 ms per PDF on a 4-vCPU cloud box, 2.5x faster than pdf-inspector head to head, and 4x to 6x faster than anydoc on office files.
- **Cites its pages.** Every page comes back with the number the reader sees: PDF pages, page breaks, slides, sheets. An AI tool can quote page 14 and be right.
- **Safe on untrusted files.** Every format bounds memory, nesting and decompressed size, and returns an error instead of panicking. No network, no files, no environment variables.

## Formats

Every format below comes out as Markdown.

| Format | Files | One page per | What you get |
|---|---|---|---|
| PDF | `.pdf` | page | headings, paragraphs, columns in reading order, tables with merged cells |
| HTML | `.html`, `.htm`, `.xhtml`, raw HTTP responses | document | the main content (`onlyMainContent: false` for the full page): headings, lists, tables, code, quotes, links, images |
| Word | `.docx` `.docm` | page break | headings, lists with the source's numbering, tables, links, footnotes |
| PowerPoint | `.pptx` `.pptm` `.ppsx` | slide | title, nested bullets, tables, chart data, SmartArt, speaker notes |
| Excel | `.xlsx` `.xlsm` | sheet | tables with values as Excel displays them |
| OpenDocument | `.odt` `.ods` `.odp` | page break, sheet, slide | the same structure as Word, Excel and PowerPoint |
| Rich Text | `.rtf` | page break | headings, lists, tables, links, footnotes, legacy code pages and CJK |
| CSV | `.csv` `.tsv` | 1,000 rows | tables, header repeated on each page |
| Feeds | RSS, Atom, sitemaps | document | items with titles, links and dates; URL tables |
| EPUB | `.epub` | chapter | each document of the reading order, as HTML converts |
| Text and Markdown | `.txt`, `.md`, `robots.txt`, any other text | document | text as paragraphs with its lines; Markdown as written |
| JSON | `.json`, JSON Lines, API responses | document | a code block, laid out one member per line when it came on one line |
| XML | any XML no other reader claims | document | its text in order, each piece labelled with its element |
| Subtitles | `.srt`, `.vtt` | document | one paragraph per cue, opening with its start time |
| Notebooks | `.ipynb` | document | Markdown cells as written, code cells and their text output as code |
| ZIP | `.zip` | each file's pages | every document inside, converted in order under its path |
| tar | `.tar`, `.tar.gz`, `.tgz` | each file's pages | the same as ZIP |
| gzip | `.gz` of one file | the file's pages | the file inside, as its own format converts |
| Web archives | `.warc`, `.warc.gz` | each response's pages | every successful response, in order under its address, with links resolved against it; requests, redirects, errors, stylesheets, scripts and images left out |
| Saved web pages | `.mht`, `.mhtml` | document | the saved page as HTML converts, with links resolved against the address it was saved from |

The format comes from the bytes, not the file name.

## Install

One Rust library, four ways to call it. Every way reads every format, takes the same options and returns the same result.

| Use it from | Install | Package |
|---|---|---|
| The command line | `cargo install --path cli` from a checkout | [`cli`](cli/README.md) |
| Rust | `cargo add stophy-parser` | [`stophy-parser`](https://crates.io/crates/stophy-parser) |
| TypeScript and JavaScript: Node.js, Bun, browsers | `npm install @stophy/parser` | [`bindings/wasm`](bindings/wasm/README.md) |
| Python 3.9 or later | `pip install stophy-parser` | [`bindings/python`](bindings/python/README.md) |

> Pre-release: nothing is on crates.io, npm or PyPI yet, and the API may change before 0.1. Until then, build from a checkout; each package's README says how.

## Quick start

### Command line

```sh
cargo install --path cli
parser report.pdf > report.md                                # Markdown on stdout
parser --pages 2-4 slides.pptx                               # only slides 2 to 4
parser --json --base-url https://news.example/a page.html    # pages, metadata, links, images, outline
parser --json --chunks 1500 book.epub                        # adds cited chunks
curl -s https://news.example/a | parser --base-url https://news.example/a -
```

> Every flag, the JSON shape and exit statuses: [`cli/README.md`](cli/README.md)

### Rust

```sh
cargo add stophy-parser
```

```rust
let bytes = std::fs::read("report.pdf")?;
let document = stophy_parser::parse(&bytes, stophy_parser::ParseOptions::default())?;
for page in &document.pages {
    println!("page {}\n{}", page.number, page.markdown);
}
```

> Full API: [docs.rs/stophy-parser](https://docs.rs/stophy-parser)

### TypeScript and JavaScript

```sh
npm install @stophy/parser
```

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const { pages, outline } = await parse(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
```

> Node.js, Bun and browsers, every option and type: [`bindings/wasm/README.md`](bindings/wasm/README.md)

### Python

```sh
pip install stophy-parser
```

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

> Every option, error kind and type: [`bindings/python/README.md`](bindings/python/README.md)

The format comes from the bytes, not the file name, so every call above reads any format in the table.

## Options

Every option is optional, with the same meaning in each language. The names follow the Stophy API's `parse`, so code written for it reads the same.

| Option | CLI | Rust (`ParseOptions`) | TypeScript | Python | What it does |
|---|---|---|---|---|---|
| Pages | `--pages 2-4` | `pages: Some(2..=4)` | `pages: { start: 2, end: 4 }` | `pages=(2, 4)` or `pages=3` | Converts only this one-based, inclusive range. `total_pages` still counts every page. |
| Input format | `--input-format csv` | `input_format: Some(Format::Csv)` | `inputFormat: "csv"` | `input_format="csv"` | Reads the bytes as this format instead of detecting it. CSV and TSV have no magic bytes, so say so when you know. |
| Formats | `--formats html,rawHtml` | `formats: vec![OutputFormat::Html]` | `formats: ["html", "rawHtml"]` | `formats=["html", "rawHtml"]` | What to return. `html` writes each HTML page as cleaned, semantic HTML in `page.html`; `rawHtml` writes its HTML as sent in `page.rawHtml` (`raw_html` in Rust and Python). Markdown, links and images always come back, so `markdown`, `links` and `images` are accepted and change nothing. |
| Base URL | `--base-url URL` | `base_url` | `baseUrl` | `base_url` | The web page's address, for resolving relative links and images. |
| Only main content | `--only-main-content false` | `only_main_content: false` | `onlyMainContent: false` | `only_main_content=False` | `true` by default: converts only an HTML page's main content. `false` converts the whole page. |
| Include tags | `--include-tags SEL` | `include_tags` | `includeTags` | `include_tags` | CSS selectors for the parts of an HTML page to convert; replaces main-content detection. |
| Exclude tags | `--exclude-tags SEL` | `exclude_tags` | `excludeTags` | `exclude_tags` | CSS selectors for parts of an HTML page to leave out. |
| Chunks | `--chunks 1500` | `chunk_chars: Some(1500)` | `chunkChars: 1500` | `chunk_chars=1500` | Also splits the Markdown into cited chunks of at most this many characters. |

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`; anything else is an error, never silently ignored.

## The result

| Field | What it holds |
|---|---|
| `pages` | Each page's `number` as the reader sees it (PDF page, page break, slide, sheet), its `markdown`, its `html` when cleaned HTML is asked for, and `ocr`: a scanned PDF page, one that draws images but no text, comes back empty and marked as needing OCR, so you can send just that page to an OCR service. |
| `total_pages` | Every page of the document, including those outside `pages`. |
| `metadata` | Title, description, author, language, published and modified dates and keywords, from HTML tags and JSON-LD, Office and OpenDocument properties, a PDF's document information, an EPUB's package or a feed's channel. HTML pages add site name, canonical URL, preview image, favicon and every `<meta>` tag. |
| `links`, `images` | Each address in the Markdown once, with its link text or alternative text. Embedded office images have no address, so they are not listed. |
| `outline` | Every heading with its level and page. |
| `chunks` | With chunks asked for: pieces of at most the size limit that start at a heading or between blocks; a longer table splits between rows and repeats its header, and longer code stays fenced in each piece. Each names its first and last page and the headings it sits under. |

Field names follow each language: `total_pages` in Rust and Python, `totalPages` in TypeScript and the CLI's `--json`.

## Errors

Every document is treated as untrusted. Memory, nesting and decompressed size are bounded, and a document that breaks a limit or cannot be read returns an error; parser never panics or hangs on input. The errors a caller acts on:

| Error | When |
|---|---|
| Invalid page range | `pages` is empty or starts before page 1 |
| Page out of range | `pages` ends after the document's last page |
| Page failed | one PDF page could not be read |
| Protected | the PDF needs a password or forbids text extraction |
| Too large | the document exceeds the size, nesting or decompression limits |
| Invalid selector | a selector in `includeTags` or `excludeTags` is not supported |
| Unreadable | the bytes are not a readable document of their format |

Rust returns `ParseError`, with one unreadable variant per format. Python raises `ParseError` with these as its `kind`. TypeScript rejects with an `Error` whose message says which. The CLI prints the message and exits with status 1.

## Benchmarks

Every number below is measured, and every harness is in this repository so you can run it yourself.

### PDF

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/pdf-benchmark-dark.svg">
  <img src="assets/pdf-benchmark-light.svg" alt="Overall scores from the earlier opendataloader-bench run, when parser scored 0.924">
</picture>

| Engine | Overall | Reading order | Tables | Headings |
|---|---:|---:|---:|---:|
| **parser** | **0.928** | **0.951** | 0.927 | **0.875** |
| opendataloader hybrid | 0.907 | 0.934 | **0.928** | 0.821 |
| nutrient | 0.885 | 0.925 | 0.708 | 0.819 |
| docling | 0.882 | 0.898 | 0.887 | 0.824 |
| pdf-inspector | 0.870 | 0.911 | 0.800 | 0.777 |
| marker | 0.867 | 0.890 | 0.808 | 0.819 |
| mineru | 0.835 | 0.857 | 0.873 | 0.759 |
| opendataloader | 0.831 | 0.902 | 0.489 | 0.739 |
| pymupdf4llm | 0.735 | 0.885 | 0.401 | 0.424 |
| markitdown | 0.589 | 0.844 | 0.273 | 0.000 |

200 real-world PDFs, scored 0 to 1 by the benchmark's own evaluator. parser and pdf-inspector ran on our hardware; every other engine's scores come from the predictions its maintainers committed to the benchmark, re-scored with the same evaluator version. Run ours with `bench/score.sh <opendataloader-bench checkout>`.

Speed, head to head on one 4-vCPU AMD EPYC cloud machine, both libraries in one Rust process, same 200 files:

| | parser | pdf-inspector |
|---|---:|---:|
| Whole corpus | **0.65 s** | 1.65 s |
| Per document, median | **2.7 ms** | 4.4 ms |
| Per document, p95 | **6.3 ms** | 25 ms |
| Slowest document | **84 ms** | 290 ms |
| Documents with no output | **0** | 2 |

### HTML to Markdown: main-content extraction

| Extractor | F1 | Precision | Recall |
|---|---:|---:|---:|
| **parser** | **0.980** | 0.972 | 0.987 |
| rs-trafilatura | 0.970 | 0.951 | 0.990 |
| Zyte AutoExtract | 0.970 | 0.984 | 0.956 |
| Trafilatura 2.0 | 0.958 | 0.938 | 0.978 |
| Readability.js | 0.947 | 0.914 | 0.982 |

The 181 pages of the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark), scored by its own evaluator against every extractor in its published table. parser takes 2.4 million CPU instructions on the median page, single-threaded. Run it with `bench/articles.sh <checkout>`.

### Word, Excel, PowerPoint

| Format | parser | anydoc | parser median | anydoc median |
|---|---:|---:|---:|---:|
| Word | **79.1** | 76.1 | **4.0 ms** | 16.0 ms |
| Excel | **72.3** | 65.8 | **13.2 ms** | 55.0 ms |
| PowerPoint | 62.8 | **69.1** | **2.6 ms** | 16.5 ms |

77 public US-government documents. A blind LLM judge (`gpt-6.2-sol`) compared both tools' Markdown against each document's first six pages rendered by LibreOffice, twice with the positions swapped, on completeness, structure, formatting and cleanliness (0 to 100). Both tools ran on the same 4-vCPU cloud machine.

These scores predate the office fixes merged since: PowerPoint keeps text from slide layouts and masters, Excel shows HTML typed into cells as text, and Word keeps distinct section headers and footers. They have not been judged yet. [`bench/office`](bench/office) now ranks the parser against eight converters (anydoc, docling, markitdown, unstructured, kreuzberg, mammoth, pandoc, LibreOffice) on seven formats; its harness, corpus manifest and judge prompt are there.

### Rich Text, CSV and feeds

| Format | Result |
|---|---|
| Rich Text | 722 of 722 public files convert (Word, LibreOffice, TextEdit, WordPad; Cyrillic and Japanese). 0.2 ms median, 2.5 ms p95. 2,166 corrupted copies: no panics. |
| CSV | 67 to 150 MB/s single-threaded on 53 to 74 MB public datasets |
| RSS, Atom, sitemaps | 0.35 to 0.8 ms for typical agency feeds |

These three were measured on a busy 8-core machine, so treat them as conservative. Judged runs come next.

## How it works

Each reader turns its format into one set of blocks: headings, paragraphs, lists, tables, images. One renderer writes them as Markdown, so a table looks the same whether it came from a PDF or a spreadsheet. For PDF, parser takes positioned text from [pdf_oxide](https://crates.io/crates/pdf_oxide), finds columns and table regions from the page geometry, orders the text the way a person reads it, and promotes headings from the document's own font statistics. Pages run in parallel.

## Layout

- [`src`](src) the library. [`src/formats`](src/formats) has one reader per format; [`src/model.rs`](src/model.rs) is the shared block model and [`src/render.rs`](src/render.rs) the only Markdown writer.
- [`cli`](cli) the `parser` command.
- [`bindings/wasm`](bindings/wasm) `@stophy/parser`, the TypeScript and JavaScript package, through WebAssembly.
- [`bindings/python`](bindings/python) `stophy-parser`, the Python package.
- [`bench`](bench) quality benchmarks; [`benches`](benches) speed.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked --all-features
```

The packages have their own tests: `npm test` in [`bindings/wasm`](bindings/wasm) runs them in Node.js, Bun and a browser, and [`bindings/python`](bindings/python) uses pytest and mypy. Continuous integration runs all of them on every pull request.

[AGENTS.md](AGENTS.md) has the code rules, [CONTRIBUTING.md](CONTRIBUTING.md) the process, and [SECURITY.md](SECURITY.md) how to report a document that crashes or hangs parser.

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md).
