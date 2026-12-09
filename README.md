<h1 align="center">parser</h1>

<p align="center"><b>Turn any document into Markdown that AI tools can cite by page.</b></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

parser reads a PDF, web page, Office file, ebook or archive and returns clean Markdown for each page, with the page number a reader sees. Your AI tool can quote page 14 and be right. It runs inside your process, in Rust, TypeScript or Python, with no models, no GPU and no network calls.

```bash
pip install stophy-parser
python -c "from stophy_parser import parse; print(parse('report.pdf').pages[0].markdown)"
```

The packages are not on PyPI, npm or crates.io yet. Until the first release, build them from this repository as each guide describes.

- **Page numbers kept.** Every page comes back with its PDF page, slide, sheet or page-break number.
- **One call for every format.** PDF, HTML, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, JSON, XML, notebooks, subtitles, and ZIP, tar and web archives. The format comes from the bytes.
- **Ready for retrieval.** Metadata, links, images, a heading outline, and chunks that stay under your size limit and name their pages.
- **Safe on uploads.** Memory, nesting and decompressed size are capped, so a hostile file returns an error instead of crashing your service.

## Convert a document

Get Markdown for every page, or for a range.

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
for page in document.pages:
    print(page.number, page.markdown)
```

<details>
<summary><b>TypeScript / Rust / CLI</b></summary>

**TypeScript**
```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
```

**Rust**
```rust
let bytes = std::fs::read("report.pdf")?;
let document = stophy_parser::parse(&bytes, stophy_parser::ParseOptions {
    pages: Some(2..=4),
    ..Default::default()
})?;
```

**CLI**
```bash
parser --pages 2-4 report.pdf
```
</details>

## Read a web page

Keep the article and drop the menus, headers and footers. Ask for cleaned HTML or the raw HTML too.

```python
document = parse(
    html_bytes,
    base_url="https://example.org/article",
    exclude_tags=[".newsletter"],
    formats=["markdown", "html", "rawHtml"],
)
print(document.metadata.title, len(document.links))
```

<details>
<summary><b>TypeScript / Rust / CLI</b></summary>

**TypeScript**
```ts
const document = await parse(html, {
  baseUrl: "https://example.org/article",
  excludeTags: [".newsletter"],
  formats: ["markdown", "html", "rawHtml"],
});
```

**Rust**
```rust
let document = stophy_parser::parse(&html, stophy_parser::ParseOptions {
    base_url: Some("https://example.org/article".into()),
    exclude_tags: vec![".newsletter".into()],
    formats: vec![stophy_parser::OutputFormat::Html, stophy_parser::OutputFormat::RawHtml],
    ..Default::default()
})?;
```

**CLI**
```bash
curl -s https://example.org/article | parser --base-url https://example.org/article -
```
</details>

## Chunk for retrieval

Split the Markdown into chunks for search. Each chunk starts at a heading, stays under the limit, and names its first page, last page and the headings above it. A table split across chunks repeats its header.

```python
document = parse("handbook.pdf", chunk_chars=1500)
for chunk in document.chunks:
    print(chunk.first_page, chunk.headings, chunk.text[:80])
```

<details>
<summary><b>TypeScript / Rust / CLI</b></summary>

**TypeScript**
```ts
const { chunks } = await parse(bytes, { chunkChars: 1500 });
```

**Rust**
```rust
let document = stophy_parser::parse(&bytes, stophy_parser::ParseOptions {
    chunk_chars: Some(1500),
    ..Default::default()
})?;
```

**CLI**
```bash
parser --json --chunks 1500 handbook.pdf | jq '.chunks'
```
</details>

## Find scanned pages

A scanned PDF page has images but no text. parser returns it empty and marks it, so you send only those pages to OCR.

```python
from stophy_parser import Ocr, parse

scanned = [page.number for page in parse("contract.pdf").pages if page.ocr is Ocr.NEEDED]
```

<details>
<summary><b>TypeScript / CLI</b></summary>

**TypeScript**
```ts
const scanned = document.pages.filter((page) => page.ocr === "needed").map((page) => page.number);
```

**CLI**
```bash
parser --json contract.pdf | jq '.pages[] | select(.ocr == "needed") | .number'
```
</details>

## Install

| Language | Install | Guide |
|---|---|---|
| Python 3.9 or later | `pip install stophy-parser` | [Python](bindings/python/README.md) |
| TypeScript, in Node.js, Bun or a browser | `npm install @stophy/parser` | [TypeScript](bindings/wasm/README.md) |
| Rust | `cargo add stophy-parser` | [docs.rs](https://docs.rs/stophy-parser) |
| Command line | `cargo install --path cli` | [CLI](cli/README.md) |

Each guide lists every option, result field and error.

## Benchmarks

| Benchmark | parser | Next best |
|---|---:|---:|
| PDF, [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), 200 files, overall score | 0.928 | 0.907, opendataloader hybrid |
| HTML main content, [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark), 181 pages, F1 | 0.980 | 0.970, rs-trafilatura |
| PDF speed, same 200 files on 4 vCPU, median per file | 2.7 ms | 4.4 ms, pdf-inspector |

[bench/README.md](bench/README.md) has the full tables, the method and the commands to rerun each benchmark.

<details>
<summary><b>Formats and what one page is</b></summary>

| Format | One page is |
|---|---|
| PDF | a page |
| Word, Rich Text, OpenDocument text | the text up to a page break |
| PowerPoint, OpenDocument slides | a slide, with its speaker notes |
| Excel, OpenDocument sheets | a sheet |
| CSV, TSV | 1,000 rows, with the header repeated |
| EPUB | a chapter |
| HTML, feeds, text, JSON, XML, subtitles, notebooks | the whole document |
| ZIP, tar, gzip, WARC, MHTML | the pages of each file inside |
</details>

## Contributing

Run `cargo fmt --all --check`, `cargo clippy --all-targets --all-features --locked -- -D warnings` and `cargo test --locked --all-features` before you open a pull request. [CONTRIBUTING.md](CONTRIBUTING.md) explains the rest. To report a file that crashes or hangs parser, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE).
