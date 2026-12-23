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

parser converts PDF, web pages, Office files, EPUB and [more](#formats) to Markdown. Each page keeps the number a reader sees, so an AI tool can cite the page it quoted. It runs locally, with no models and no network. It is a Rust library with TypeScript and Python packages and a command-line tool, made by [Stophy](https://stophy.dev).

- Page numbers, an outline, and chunks that name their first and last page.
- Flags for pages it can't read: `ocr` for scanned PDF pages, `render` for web pages that need a browser.
- Bounded memory, nesting and decompressed size, because every document is untrusted.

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

```sh
parser --pages 2-4 report.pdf > report.md
```

For a web page, pass `base_url` so relative links resolve. Only the main content is kept by default. Rust examples are on [docs.rs](https://docs.rs/stophy-parser).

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

PDF: the 200 one-page documents of [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), scored from 0 to 1 with its evaluator.

| Engine | Overall | Reading order | Tables | Headings | Time | CPU |
|---|---:|---:|---:|---:|---:|---:|
| parser | 0.928 | 0.951 | 0.927 | 0.875 | 0.8 s | 0.7 s |
| PyMuPDF4LLM 2.3 | 0.863 | 0.902 | 0.773 | 0.779 | 50 s | 154 s |
| anymd 8.5.19 | 0.775 | 0.877 | 0.588 | 0.572 | 2.0 s | 1.9 s |
| Kreuzberg 4.10.4 | 0.689 | 0.850 | 0.018 | 0.479 | 4.3 s | 4.1 s |
| MarkItDown 0.1.10 | 0.589 | 0.844 | 0.273 | 0.000 | 31 s | 55 s |

Web pages: the 181 pages of the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark).

| Extractor | F1 | Precision | Recall | Time | CPU |
|---|---:|---:|---:|---:|---:|
| parser | 0.976 | 0.965 | 0.987 | 0.1 s | 0.1 s |
| Trafilatura 2.4.0 | 0.960 | 0.942 | 0.978 | 2.7 s | 2.7 s |

Every tool ran from Python with its default options and no OCR engine, one at a time, on the same 4-core 2.1 GHz Xeon. Kreuzberg's optional layout model was not used. The next best published scores, not run here, are opendataloader hybrid for PDF (0.907 overall, 0.928 on tables) and rs-trafilatura for web pages (F1 0.970). `bench/score.sh` and `bench/articles.sh` reproduce the parser scores.

## Docs

- [Rust API](https://docs.rs/stophy-parser)
- [TypeScript](bindings/wasm/README.md) and [Python](bindings/python/README.md)
- [Command line](cli/README.md)
- [llms.txt](docs/llms.txt), the API on one page for coding agents

## Contributing

Bug reports and bad conversions help most. See [CONTRIBUTING.md](CONTRIBUTING.md). Report a file that crashes or hangs parser privately, as [SECURITY.md](SECURITY.md) describes.

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md).
