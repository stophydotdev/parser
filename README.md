<h1 align="center">parser</h1>

<p align="center">
  <strong>Documents into page-cited Markdown for AI tools.</strong><br>
  PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, web archives, and ZIP and tar archives. Rust, no models, no network.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT"></a>
  <img src="https://img.shields.io/badge/status-pre--release-orange" alt="pre-release">
  <img src="https://img.shields.io/badge/opendataloader--bench-%231%20%C2%B7%200.928-2ea44f" alt="#1 on opendataloader-bench">
</p>

---

- **Most accurate on PDF and web pages.** Overall 0.928 on [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), the highest of 14 engines, ahead of tools that run machine-learning layout models; F1 0.980 on the article extraction benchmark, ahead of Trafilatura and Readability.
- **Fast without a GPU.** 3.2 ms per PDF on a 4-vCPU cloud box, 2.5x faster than pdf-inspector head to head, and 4x to 6x faster than anydoc on office files.
- **Cites its pages.** Every page comes back with the number the reader sees: PDF pages, page breaks, slides, sheets. An AI tool can quote page 14 and be right.
- **Safe on untrusted files.** Every format bounds memory, nesting and decompressed size, and returns an error instead of panicking. No network, no files, no environment variables.

> Pre-release. Nothing is published yet, and the API will change before 0.1.

## Formats

| Format | Files | One page per | What you get |
|---|---|---|---|
| PDF | `.pdf` | page | headings, paragraphs, columns in reading order, tables with merged cells |
| Web pages | HTML, raw HTTP responses | document | the main article only: headings, lists, tables, code, quotes, links, images |
| Word | `.docx` `.docm` | page break | headings, lists with the source's numbering, tables, links, footnotes |
| PowerPoint | `.pptx` `.pptm` `.ppsx` | slide | title, nested bullets, tables, chart data, SmartArt, speaker notes |
| Excel | `.xlsx` `.xlsm` | sheet | tables with values as Excel displays them |
| OpenDocument | `.odt` `.ods` `.odp` | page break, sheet, slide | the same structure as Word, Excel and PowerPoint |
| Rich Text | `.rtf` | page break | headings, lists, tables, links, footnotes, legacy code pages and CJK |
| CSV | `.csv` `.tsv` | 1,000 rows | tables, header repeated on each page |
| Feeds | RSS, Atom, sitemaps | document | items with titles, links and dates; URL tables |
| EPUB | `.epub` | chapter | each document of the reading order, as web pages convert |
| Text and Markdown | `.txt`, `.md`, `robots.txt`, any other text | document | text as paragraphs with its lines; Markdown as written |
| JSON | `.json`, JSON Lines, API responses | document | a code block, laid out one member per line when it came on one line |
| XML | any XML no other reader claims | document | its text in order, each piece labelled with its element |
| Subtitles | `.srt`, `.vtt` | document | one paragraph per cue, opening with its start time |
| Notebooks | `.ipynb` | document | Markdown cells as written, code cells and their text output as code |
| ZIP | `.zip` | each file's pages | every document inside, converted in order under its path |
| tar | `.tar`, `.tar.gz`, `.tgz` | each file's pages | the same as ZIP |
| gzip | `.gz` of one file | the file's pages | the file inside, as its own format converts |
| Web archives | `.warc`, `.warc.gz` | each response's pages | every successful response, in order under its address, with links resolved against it; requests, redirects, errors, stylesheets, scripts and images left out |
| Saved web pages | `.mht`, `.mhtml` | document | the saved page as web pages convert, with links resolved against the address it was saved from |

The format comes from the bytes, not the file name.

## Use it

From the command line:

```sh
cargo install --path cli
parser report.pdf > report.md
parser --pages 2-4 slides.pptx
parser --json --base-url https://news.example/a page.html   # pages, metadata, links, images, outline
parser --json --chunks 1500 book.epub                       # adds cited chunks
curl -s https://news.example/a | parser --base-url https://news.example/a -
```

`parser --help` lists every option. From Rust, add the crate with `cargo add stophy-parser`:

```rust
let document = stophy_parser::extract(&bytes, stophy_parser::ExtractOptions::default())?;
for page in &document.pages {
    println!("page {}\n{}", page.number, page.markdown);
}
```

Read a range with `ExtractOptions { pages: Some(2..=4), ..Default::default() }`. A scanned PDF page, one that draws images but no text, comes back empty with `page.ocr == Ocr::Needed`, so you can send just that page to OCR.

Every document also comes back with what it says about itself and what it points to:

- `document.metadata`: title, description, author, language, published and modified dates, keywords, from web page tags, Office and OpenDocument properties, PDF document info or a feed's channel. Web pages add site name, canonical URL, preview image, favicon and every `<meta>` tag, and fill gaps from their JSON-LD.
- `document.links` and `document.images`: each address in the Markdown once, with its link text or alternative text. Embedded office images have no address, so they are not listed.
- `document.outline`: every heading with its level and page.
- `document.chunks`, with `chunk_chars: Some(1500)`: the Markdown in pieces for search and retrieval. Each starts at a heading or before the size limit, never splits a paragraph, table or code block, and names its first and last page and the headings it sits under.

Options for web pages:

```rust
let options = stophy_parser::ExtractOptions {
    base_url: Some("https://news.example/2024/03/rain".into()),
    include: vec!["article".into()],              // convert only these; replaces main-content detection
    exclude: vec![".newsletter, aside".into()],   // leave these out
    cleaned_html: true,                           // also fill page.html with semantic HTML
    ..Default::default()
};
```

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`; anything else is an `InvalidSelector` error. `whole_page: true` converts the whole page instead of the main content, which also lists every link on it.

From TypeScript, use [`@stophy/parser`](bindings/wasm), the library compiled to WebAssembly. It runs in-process in Node.js, Bun and browsers, takes the same options in camelCase and returns the same document:

```ts
import { readFile } from "node:fs/promises";
import { extract } from "@stophy/parser";

const { pages, outline } = await extract(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
const article = await extract(html, { baseUrl: "https://news.example/a", chunkChars: 1500 });
```

From Python 3.9 or later, use [the `stophy-parser` package](bindings/python). It takes a path or bytes, the same options as keyword arguments, and returns frozen, typed dataclasses. It releases the GIL while it converts:

```python
from stophy_parser import extract

document = extract("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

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

### Web pages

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

77 public US-government documents. A blind LLM judge (`gpt-6.2-sol`) compared both tools' Markdown against each document's first six pages rendered by LibreOffice, twice with the positions swapped, on completeness, structure, formatting and cleanliness (0 to 100). Both tools ran on the same 4-vCPU cloud machine. PowerPoint is the one format where we trail; work on it is in progress. Harness, corpus manifest and judge prompt: [`bench/office`](bench/office).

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
- [`bindings/wasm`](bindings/wasm) the `@stophy/parser` package for TypeScript, through WebAssembly.
- [`bindings/python`](bindings/python) the Python package.
- [`bench`](bench) quality benchmarks; [`benches`](benches) speed.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked --all-features
```

[AGENTS.md](AGENTS.md) has the code rules, [CONTRIBUTING.md](CONTRIBUTING.md) the process, and [SECURITY.md](SECURITY.md) how to report a document that crashes or hangs parser.

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md).
