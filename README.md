<h1 align="center">parser</h1>

<p align="center">Documents to Markdown, one numbered page at a time.</p>

<p align="center">
  <a href="https://github.com/stophydotdev/parser/actions/workflows/checks.yml"><img src="https://github.com/stophydotdev/parser/actions/workflows/checks.yml/badge.svg" alt="checks"></a>
  <a href="https://crates.io/crates/stophy-parser"><img src="https://img.shields.io/crates/v/stophy-parser.svg" alt="crates.io"></a>
  <a href="https://docs.rs/stophy-parser"><img src="https://img.shields.io/docsrs/stophy-parser" alt="docs.rs"></a>
  <a href="https://www.npmjs.com/package/@stophy/parser"><img src="https://img.shields.io/npm/v/@stophy/parser.svg" alt="npm"></a>
  <a href="https://pypi.org/project/stophy-parser/"><img src="https://img.shields.io/pypi/v/stophy-parser.svg" alt="PyPI"></a>
</p>

<p align="center">
  <a href="https://stophy.dev"><strong>Stophy</strong></a> ·
  <a href="https://docs.rs/stophy-parser">Docs</a> ·
  <a href="https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml">Report a bad conversion</a>
</p>

parser converts PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB and archives to Markdown. Each page keeps the number a reader sees, so an AI tool can cite the page it quoted. It detects the format from the bytes and runs locally, with no models and no network.

It is a Rust library with TypeScript and Python packages and a command-line tool. [Stophy](https://stophy.dev) uses it to read every page and file its API returns.

## What you get

- Page numbers for every page, plus an outline with the page of each heading.
- Chunks for retrieval that name their first and last page.
- Flags for pages it can't read: `ocr` for scanned PDF pages and `render` for web pages that need a browser.
- Bounded memory, nesting and decompressed size. A hostile file returns an error instead of crashing or hanging.

## Install

| Language | Command |
|---|---|
| Rust | `cargo add stophy-parser` |
| TypeScript (Node.js 22.12+, Bun, browsers) | `npm install @stophy/parser` |
| Python 3.9+ | `pip install stophy-parser` |
| Command line | `cargo install --path cli` |

## Use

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

let bytes = std::fs::read("report.pdf")?;
let options = ParseOptions { pages: Some(2..=4), ..ParseOptions::default() };
for page in &parse(&bytes, options)?.pages {
    println!("{} {}", page.number, page.markdown);
}
```

```sh
parser --pages 2-4 report.pdf > report.md
```

For a web page, pass `base_url` so relative links resolve. Main content is kept by default. `exclude_tags` and `include_tags` take CSS selectors. `chunk_chars` splits the Markdown into chunks of at most that many characters, and `page_count` counts pages without converting them.

## Formats

| Format | Files | One page is |
|---|---|---|
| PDF | `.pdf` | a page |
| HTML | `.html`, `.htm`, `.xhtml` | the document |
| Word | `.docx`, `.docm` | the text up to a page break |
| PowerPoint | `.pptx`, `.pptm`, `.ppsx` | a slide with its notes |
| Excel | `.xlsx`, `.xlsm` | a sheet |
| OpenDocument | `.odt`, `.ods`, `.odp` | a page break, a sheet or a slide |
| Rich Text | `.rtf` | the text up to a page break |
| CSV | `.csv`, `.tsv` | 1,000 rows with the header repeated |
| Feeds | RSS, Atom, sitemaps | the document |
| EPUB | `.epub` | a chapter |
| Text and data | `.txt`, `.md`, `.json`, `.xml`, `.srt`, `.vtt`, `.ipynb` | the document |
| Archives | `.zip`, `.tar`, `.tar.gz`, `.gz`, `.warc`, `.mht` | each file inside, under its path |

Old binary Office files (`.doc`, `.xls`, `.ppt`) and password-protected files return an error.

## Performance

PDF, 200 documents from [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), scored from 0 to 1 with its evaluator:

| Engine | Overall | Reading order | Tables | Headings |
|---|---:|---:|---:|---:|
| parser | 0.931 | 0.951 | 0.930 | 0.884 |
| opendataloader hybrid | 0.907 | 0.934 | 0.928 | 0.821 |
| docling | 0.882 | 0.898 | 0.887 | 0.824 |
| marker | 0.861 | 0.890 | 0.808 | 0.796 |

Web pages, 181 pages from the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark):

| Extractor | F1 | Precision | Recall |
|---|---:|---:|---:|
| parser | 0.977 | 0.966 | 0.989 |
| Trafilatura 2.0.0 | 0.958 | 0.938 | 0.978 |
| Readability.js 0.6.0 | 0.947 | 0.914 | 0.982 |

Measured on the source after 0.5.0. `bench/score.sh` and `bench/articles.sh` reproduce them.

## Docs

- [Rust API](https://docs.rs/stophy-parser)
- [TypeScript](bindings/wasm/README.md) and [Python](bindings/python/README.md)
- [Command line](cli/README.md)
- [llms.txt](docs/llms.txt), the API on one page for coding agents

## Contributing

Bug reports and bad conversions help most. See [CONTRIBUTING.md](CONTRIBUTING.md). Report a file that crashes or hangs parser privately, as [SECURITY.md](SECURITY.md) describes.

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md).
