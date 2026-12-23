# parser

[![crates.io](https://img.shields.io/crates/v/stophy-parser)](https://crates.io/crates/stophy-parser) [![npm](https://img.shields.io/npm/v/@stophy/parser)](https://www.npmjs.com/package/@stophy/parser) [![PyPI](https://img.shields.io/pypi/v/stophy-parser)](https://pypi.org/project/stophy-parser/) [![MIT license](https://img.shields.io/badge/license-MIT-blue)](https://github.com/stophydotdev/parser/blob/main/LICENSE)

Converts documents to Markdown for AI tools, one numbered page at a time, for Python, TypeScript and Rust. It reads PDF, web pages, Word, PowerPoint, Excel, EPUB and more, on your machine, with no models and no network.

- **Answers you can cite.** Every page, heading and chunk carries its page number.
- **First on two public benchmarks.** 0.928 on 200 PDFs, against 0.907 for the next engine. F1 0.976 on 181 web pages, against 0.970.
- **Fast.** A PDF page takes about 3 ms and a web page 0.3 ms, on a 2.1 GHz server.
- **Says what it could not read.** Scanned pages and JavaScript apps come back marked, so you send only those to OCR or a browser.
- **Made for files you do not trust.** Memory, nesting and unpacked size are bounded.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/pdf-benchmark-dark.svg">
  <img src="assets/pdf-benchmark-light.svg" alt="Overall score of 13 engines on 200 PDFs: parser 0.928, opendataloader hybrid 0.907, nutrient 0.885, docling 0.882, marker 0.867">
</picture>

[Benchmarks](docs/benchmarks.md) has every number, how we measured it and where we lose.

## Quick start

### Python

```bash
pip install stophy-parser
```

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

### TypeScript

```bash
npm install @stophy/parser
```

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
for (const page of document.pages) {
  console.log(page.number, page.markdown);
}
```

### Rust

```bash
cargo add stophy-parser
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

### Command line

```bash
cargo install --git https://github.com/stophydotdev/parser --locked parser-cli
parser --pages 2-4 report.pdf > report.md
```

**Coming from MarkItDown, Docling, PyMuPDF4LLM or Trafilatura?** [Switching](docs/switching.md) shows the call that replaces yours, and what behaves differently.

## What you get

A small PDF, with `chunk_chars=1500`:

```python
document.pages[0].markdown
# "# Results\n\nThe survey reached every district office in the region during\n..."

document.outline
# (Heading(level=1, text='Results', page=1), Heading(level=2, text='Method details', page=1))

document.chunks[1]
# Chunk(text='## Method details\n\nEach office reported...', first_page=1, last_page=1,
#       headings=('Results', 'Method details'))
```

It also has the document's metadata, links and images. [The Markdown you get](docs/guide/output.md) shows how tables, lists and notes are written.

## What it reads

| Format | Files | One page is |
|---|---|---|
| PDF | `.pdf` | a page |
| Web pages | `.html`, `.xhtml`, `.mht` | the document |
| Word | `.docx`, `.docm` | the text up to a page break |
| PowerPoint | `.pptx`, `.pptm`, `.ppsx` | a slide with its notes |
| Excel | `.xlsx`, `.xlsm` | a sheet |
| OpenDocument | `.odt`, `.ods`, `.odp` | the text up to a page break, a sheet or a slide |
| Rich Text | `.rtf` | the text up to a page break |
| CSV | `.csv`, `.tsv` | 1,000 rows, with the header repeated |
| Feeds | RSS, Atom, sitemaps | the document |
| EPUB | `.epub` | a chapter |
| Text and data | `.txt`, `.md`, `.json`, `.xml`, `.srt`, `.vtt`, `.ipynb` | the document |
| Archives | `.zip`, `.tar`, `.tar.gz`, `.gz`, `.warc` | the pages of each file inside |

It finds the format from the bytes. It has no OCR, and old Office files (`.doc`, `.xls`, `.ppt`) and files with a password return an error.

## Documentation

- [Pages](docs/guide/pages.md): page ranges, counting pages, the outline
- [The Markdown you get](docs/guide/output.md): how tables, lists, notes and images are written
- [Web pages](docs/guide/web-pages.md): main content, CSS selectors, links, metadata, feeds and sitemaps
- [Chunks for retrieval](docs/guide/chunks.md): pieces that name their pages and headings
- [Scans and JavaScript pages](docs/guide/scans.md): finding what needs OCR or a browser
- [Formats](docs/guide/formats.md): every format, what one page is, archives, CSV
- [Many documents](docs/guide/many-documents.md): threads, workers, deadlines
- [Untrusted files](docs/guide/untrusted-files.md): limits, and what they do not cover
- [Errors](docs/guide/errors.md): what can fail, and what to do
- [Switching](docs/switching.md) from another converter
- [Benchmarks](docs/benchmarks.md): every number, how we measured it and where we lose
- [llms-full.txt](llms-full.txt): all of it in one file, for AI tools

More about each package: [Python](bindings/python/README.md), [TypeScript](bindings/wasm/README.md), the [command line](cli/README.md), and Rust's [API reference](https://docs.rs/stophy-parser).

## Platforms

Python 3.9 or later, with wheels for Linux, macOS and Windows. Node.js 22.12 or later, Bun and browsers. Rust 1.100 or later.

## Contributing

The best help is a public document that converts badly: send a [conversion report](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml). Read [CONTRIBUTING.md](CONTRIBUTING.md) before a pull request, and report a file that crashes or hangs parser [privately](SECURITY.md).

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md). [Stophy](https://stophy.dev) uses parser to read every page and file its API returns.
