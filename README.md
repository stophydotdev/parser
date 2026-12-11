<h1 align="center">parser</h1>

<p align="center">Documents into page-numbered Markdown an AI tool can cite.</p>

<p align="center">
  <a href="https://github.com/stophydotdev/parser/actions/workflows/checks.yml"><img src="https://github.com/stophydotdev/parser/actions/workflows/checks.yml/badge.svg" alt="checks"></a>
  <a href="https://crates.io/crates/stophy-parser"><img src="https://img.shields.io/crates/v/stophy-parser.svg" alt="crates.io"></a>
  <a href="https://docs.rs/stophy-parser"><img src="https://img.shields.io/docsrs/stophy-parser" alt="docs.rs"></a>
  <a href="https://www.npmjs.com/package/@stophy/parser"><img src="https://img.shields.io/npm/v/@stophy/parser.svg" alt="npm"></a>
  <a href="https://pypi.org/project/stophy-parser/"><img src="https://img.shields.io/pypi/v/stophy-parser.svg" alt="PyPI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT licensed"></a>
</p>

<p align="center">
  <a href="https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml"><strong>Report a bad conversion</strong></a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="https://stophy.dev">Stophy</a>
</p>

parser converts a document to Markdown one page at a time and keeps each page's number, so an AI tool can say which page it quoted. It reads PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives, and finds the format from the bytes. It is a Rust library with packages for TypeScript and Python and a command-line tool. It runs locally: no models, no network.

## What makes it different

- **Pages that keep their numbers.** A PDF page, a Word page break, a slide, a sheet, an EPUB chapter. Every page comes back with the number a reader sees, plus an outline with the page of each heading and chunks that name their first and last page.
- **Says what it could not read.** A scanned PDF page comes back with `ocr` set to needed, and a web page that is a JavaScript application comes back with `render` set to needed, so you send only those pages on to OCR or a browser.
- **Built for untrusted files.** Memory, nesting and decompressed size are bounded. A document that breaks a limit returns an error; it does not panic or hang.
- **Measured.** First on 200 PDFs in opendataloader-bench and on 181 pages in the article extraction benchmark. See [Performance](#performance).

## Quick start

| Use it from | Install |
|---|---|
| Rust | `cargo add stophy-parser` |
| TypeScript or JavaScript (Node.js 22.12 or later, Bun, browsers) | `npm install @stophy/parser` |
| Python 3.9 or later | `pip install stophy-parser` |
| The command line | `cargo install --path cli` from a checkout |

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
for (const page of document.pages) console.log(page.number, page.markdown);
```

```rust
use stophy_parser::{ParseOptions, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("report.pdf")?;
    let options = ParseOptions { pages: Some(2..=4), ..ParseOptions::default() };
    for page in &parse(&bytes, options)?.pages {
        println!("{} {}", page.number, page.markdown);
    }
    Ok(())
}
```

```sh
parser --pages 2-4 report.pdf > report.md
```

## Read a web page

Give the page's address so relative links resolve, and name what to keep or drop with CSS selectors. Menus, headers and footers are left out unless you turn `only_main_content` off.

```python
article = parse(
    html_bytes,
    base_url="https://example.org/article",
    exclude_tags=[".newsletter", "aside"],
    formats=["html"],
)
print(article.metadata.title, article.pages[0].markdown)
```

`page_links` lists every link on a page, not only those in the main content, for following links as a crawler does.

## Chunk for retrieval

`chunk_chars` returns the Markdown in pieces of at most that many characters. Each piece starts at a heading or between blocks and lists its first page, last page and the headings above it. A table split across pieces repeats its header.

```python
for chunk in parse("handbook.pdf", chunk_chars=1500).chunks:
    print(chunk.first_page, chunk.last_page, chunk.headings)
```

## Find the pages that need OCR

```python
from stophy_parser import Ocr, parse

scanned = [page.number for page in parse("scan.pdf").pages if page.ocr == Ocr.NEEDED]
```

## Price a job before converting it

`page_count` reports the `total_pages` that `parse` would, reading as little as the format allows. A PDF counts its page tree, a PowerPoint file its slides and an Excel file its visible sheets without reading a page.

```sh
parser --page-count report.pdf
```

## Formats

| Format | Files | One page is |
|---|---|---|
| PDF | `.pdf` | a page |
| HTML | `.html`, `.htm`, `.xhtml`, raw HTTP responses | the document |
| Word | `.docx`, `.docm` | the text up to a page break |
| PowerPoint | `.pptx`, `.pptm`, `.ppsx` | a slide, with its speaker notes |
| Excel | `.xlsx`, `.xlsm` | a sheet |
| OpenDocument | `.odt`, `.ods`, `.odp` | the text up to a page break, a sheet or a slide |
| Rich Text | `.rtf` | the text up to a page break |
| CSV | `.csv`, `.tsv` | 1,000 rows, with the header repeated |
| Feeds | RSS, Atom, sitemaps | the document |
| EPUB | `.epub` | a chapter |
| Text, Markdown, JSON, XML, subtitles, notebooks | `.txt`, `.md`, `.json`, `.xml`, `.srt`, `.vtt`, `.ipynb` | the document |
| Archives | `.zip`, `.tar`, `.tar.gz`, `.gz`, `.warc`, `.mht` | the pages of each file inside, under its path |

Old binary Office files (`.doc`, `.xls`, `.ppt`) and password-protected files return an error that says so.

## Performance

Quality from `bench/score.sh` and `bench/articles.sh`, run on parser at commit `9dd4cf7` on an Intel Core i5-10310U (4 cores) under Linux 7.3.6. Scores don't depend on the machine. The other engines' PDF scores are predictions their maintainers committed to opendataloader-bench (at `7af1d8f`), rescored by its evaluator; the article scores come from the benchmark's own evaluator, 200 bootstrap samples.

**PDF**: 200 documents, scored from 0 to 1.

| Engine | Overall | Reading order | Tables | Headings |
|---|---:|---:|---:|---:|
| **parser** | **0.928** | 0.951 | 0.927 | **0.875** |
| opendataloader hybrid | 0.907 | 0.934 | 0.928 | 0.821 |
| nutrient | 0.885 | 0.925 | 0.708 | 0.819 |
| docling | 0.882 | 0.898 | 0.887 | 0.824 |
| marker | 0.861 | 0.890 | 0.808 | 0.796 |
| mineru | 0.831 | 0.857 | 0.873 | 0.743 |

**Web pages**: 181 pages of the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark).

| Extractor | F1 | Precision | Recall |
|---|---:|---:|---:|
| **parser** | **0.980** | 0.972 | 0.987 |
| rs-trafilatura | 0.970 | 0.951 | 0.990 |
| Trafilatura 2.0.0 | 0.958 | 0.938 | 0.978 |
| Readability.js 0.6.0 | 0.947 | 0.914 | 0.982 |

Speed has its own harness (`cargo bench`, and the `pages` and `corpus` examples) and is not in this table: the machine above was shared with other builds, so its times would not be repeatable. Office documents are scored by a language model in [bench/office](bench/office); see that folder for its method and how to rerun it.

## How it works

Each format's reader turns the document into the same blocks: headings, paragraphs, lists, tables and images. One renderer writes those blocks as Markdown, so a table looks the same whether it came from a PDF or a spreadsheet. For PDF, parser reads positioned text with [pdf_oxide](https://crates.io/crates/pdf_oxide), finds columns and tables from the page layout, puts the text in reading order, and picks headings from the font sizes.

## Documentation

- [Rust](https://docs.rs/stophy-parser): the library's API
- [TypeScript](bindings/wasm/README.md) and [Python](bindings/python/README.md): install, options, types and errors
- [Command line](cli/README.md): every flag and the JSON it prints
- [bench](bench): the harnesses behind the tables above
- [AGENTS.md](AGENTS.md): layout, checks and design rules for contributors and coding agents
- [llms.txt](docs/llms.txt): the API and its rules on one page, for coding agents

## Contributing

There is one maintainer, so small, focused changes are the ones that get merged. The most useful thing you can send is a [conversion report](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml): a public document that converts badly. Read [CONTRIBUTING.md](CONTRIBUTING.md) before a pull request, and report a document that crashes or hangs parser as [SECURITY.md](SECURITY.md) describes.

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md).
