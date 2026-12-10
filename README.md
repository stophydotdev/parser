# parser

parser converts documents to Markdown one page at a time and keeps each page's number, so an AI tool can cite the page it quotes. It reads PDF, HTML, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives. It is a Rust library with packages for TypeScript and Python and a command-line tool. It runs locally and uses no models or network.

## Install

| Use it from | Install | Docs |
|---|---|---|
| Rust | `cargo add stophy-parser` | [docs.rs/stophy-parser](https://docs.rs/stophy-parser) |
| TypeScript or JavaScript, in Node.js 22.12 or later, Bun or a browser | `npm install @stophy/parser` | [bindings/wasm](bindings/wasm/README.md) |
| Python 3.9 or later | `pip install stophy-parser` | [bindings/python](bindings/python/README.md) |
| The command line | `cargo install --path cli` from a checkout | [cli](cli/README.md) |

## Use

```rust
let bytes = std::fs::read("report.pdf")?;
let document = stophy_parser::parse(&bytes, stophy_parser::ParseOptions::default())?;
for page in &document.pages {
    println!("page {}\n{}", page.number, page.markdown);
}
```

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
```

```python
from stophy_parser import parse

document = parse("report.pdf", pages=(2, 4))
```

```sh
parser report.pdf > report.md
parser --json --chunks 1500 book.epub
```

parser detects the format from the bytes, not the file name.

`page_count` returns the `total_pages` that `parse` would report while reading as little as the format allows, so you can price or split a job before converting it. A PDF counts its page tree, a PowerPoint file its slides and an Excel file its visible sheets without reading any page. Web pages, feeds and other one-page formats are one page. Word, OpenDocument, RTF, CSV, EPUB and archives are read to find where their pages break. Python has `page_count`, TypeScript `pageCount`, and the CLI `--page-count`.

## What you get back

| Field | Contents |
|---|---|
| `pages` | Each page's `number`, its `markdown`, `ocr` and `render`. A scanned PDF page has no text, so it comes back empty with `ocr` set to needed, and you can send only that page to OCR. A scan that carries only a short header, footer or page number as text is needed too, with that text as its Markdown. A web page that is a JavaScript application, with scripts but no readable text beyond a "Loading..." notice, comes back with `render` set to needed, so you know to load it in a browser. |
| `total_pages` | The number of pages in the document, including pages outside the `pages` option. |
| `metadata` | Title, description, author, language, dates and keywords that the document declares about itself. HTML pages also give site name, canonical URL, preview image, favicon and every `<meta>` tag. |
| `links`, `images` | Each address in the Markdown once, with its link text or alt text. |
| `outline` | Every heading with its level and page. |
| `chunks` | With the chunks option, the Markdown in pieces for retrieval. Each piece starts at a heading or between blocks and lists its first page, last page and the headings above it. |
| `attributes` | With the attributes option, the values each query read, in page order. |
| `entries` | For RSS, Atom and sitemaps, each item or address in order: its `url`, its `title`, when it last changed (`updated`, as the document writes it), and `is_sitemap` for the sitemaps a sitemap index lists. Up to 50,000. |
| `truncated` | True when a limit left part of the document out, such as files past the 10,000th in an archive or entries past the 50,000th in a feed or sitemap. Pages outside the `pages` option do not count. |

A web page whose body has no text but whose JSON-LD holds the article (`articleBody`), as many sites built with JavaScript frameworks do, converts from that article.

`page_count` counts a document's pages without converting it, for example to price a job first. In Rust, `decode` turns a body that isn't a document, such as JSON from an API or a `.xml.gz` sitemap, into text. It removes `gzip`, `deflate`, `br` and `zstd` codings, finds the character set, and refuses past a byte limit you set.

To follow links as a crawler does, `page_links` lists every `<a href>` and `<area href>` on a web page, not only those in the main content: resolved against `<base href>` and the base URL, without fragments, each once.

Rust and Python name fields in snake case, such as `total_pages`. TypeScript and the CLI's `--json` use camel case, such as `totalPages`.

## Options

All options are optional and mean the same in every language.

| Rust and Python | TypeScript | CLI | Effect |
|---|---|---|---|
| `pages` | `pages` | `--pages 2-4` | Converts only this page range. Pages count from 1 and the range includes both ends. A range that runs past the last page stops there. |
| `input_format` | `inputFormat` | `--input-format csv` | Reads the bytes as this format instead of detecting it. Use it for CSV and TSV, which have no signature to detect. |
| `content_type` | `contentType` | `--content-type VALUE` | The `Content-Type` header the bytes came with, such as `text/html; charset=windows-1251`. It marks the bytes as a web page and names their character set. A raw HTTP response's own `Content-Type` wins. |
| `formats` | `formats` | `--formats html,rawHtml` | `html` adds each HTML page as cleaned HTML in `page.html`. `rawHtml` adds the HTML as it came in. Markdown, links and images always come back. |
| `base_url` | `baseUrl` | `--base-url URL` | The page's address, used to resolve relative links and images. |
| `only_main_content` | `onlyMainContent` | `--only-main-content false` | On by default, so an HTML page converts without its menus, headers and footers. Set it to false to convert the whole page. |
| `include_tags` | `includeTags` | `--include-tags SEL` | CSS selectors for the parts of an HTML page to convert. They replace main-content detection. |
| `exclude_tags` | `excludeTags` | `--exclude-tags SEL` | CSS selectors for parts of an HTML page to leave out. |
| `chunk_chars` | `chunkChars` | `--chunks 1500` | Also returns `chunks` of at most this many characters. A table split across chunks repeats its header. |
| `images` | `images` | `--images omit` | How web pages write images. `link`, the default, writes `![alt](address)` for images with an address. `inline` also keeps inline `data:` images. `omit` leaves images out. |
| `max_output_bytes` | `maxOutputBytes` | `--max-output-bytes N` | Fails with an error once the parsed page or the returned text would pass this many bytes. |
| `attributes` | `attributes` | `--attribute 'a.download@href'` | Reads an attribute from every element a selector matches in the converted content, such as each download link's `href`. |
| `stop` | | | Rust only. A `Stop` that ends the parse partway with `ParseError::Stopped` once you call `stop()` on a clone of it, from any thread. Use it for deadlines and for clients that go away. |

Selectors take any CSS selector a browser's `querySelectorAll` accepts, such as `div[data-role=body]:not(.ad)`, `li:nth-child(2n)` or `h2 + p`, except pseudo-classes that depend on state, such as `:hover`, and `:is()`, `:where()` and `:has()`. Those return an error. parser doesn't keep `<html>`, `<head>` and `<body>` as elements, so name what is inside them: `main`, not `body > main`.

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
| Text and Markdown | `.txt`, `.md` and other text | the document |
| JSON | `.json`, JSON Lines | the document, as a code block |
| XML | XML that no other reader handles | the document |
| Subtitles | `.srt`, `.vtt` | the document, one paragraph per cue |
| Notebooks | `.ipynb` | the document |
| Archives | `.zip`, `.tar`, `.tar.gz`, `.gz` | the pages of each file inside, under its path |
| Web archives | `.warc`, `.warc.gz`, `.mht`, `.mhtml` | the pages of each saved response, under its address |

## Errors

parser treats every document as untrusted. It limits memory, nesting depth and decompressed size, and returns an error when a document breaks a limit or cannot be read. The errors are an invalid page range or one that starts after the last page, a PDF page that fails to read, a password-protected PDF or Office file, an old binary Office file (`.doc`, `.xls`, `.ppt`), a document over the limits, output over `max_output_bytes`, an unsupported selector, an unreadable document, and a parse stopped through the `stop` option. Rust returns `ParseError`. Python raises `ParseError` with a `kind`. TypeScript rejects with an `Error`. The CLI prints the message and exits with status 1.

## Benchmarks

Each harness is in [bench](bench), so you can rerun these numbers.

### PDF

200 PDFs from [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), scored from 0 to 1 by its evaluator. parser and pdf-inspector ran on our machine. The other scores come from predictions the engines' maintainers committed to the benchmark, rescored with the same evaluator. Run `bench/score.sh <checkout>`.

| Engine | Overall | Reading order | Tables | Headings |
|---|---:|---:|---:|---:|
| parser | 0.928 | 0.951 | 0.927 | 0.875 |
| opendataloader hybrid | 0.907 | 0.934 | 0.928 | 0.821 |
| docling | 0.882 | 0.898 | 0.887 | 0.824 |
| pdf-inspector | 0.870 | 0.911 | 0.800 | 0.777 |
| marker | 0.867 | 0.890 | 0.808 | 0.819 |

On one 4-vCPU machine, parser converted the 200 files in 0.65 s with a median of 2.7 ms per file. pdf-inspector took 1.65 s with a median of 4.4 ms.

### HTML

The 181 pages of the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark), scored by its evaluator. Run `bench/articles.sh <checkout>`.

| Extractor | F1 | Precision | Recall |
|---|---:|---:|---:|
| parser | 0.980 | 0.972 | 0.987 |
| rs-trafilatura | 0.970 | 0.951 | 0.990 |
| Trafilatura 2.0 | 0.958 | 0.938 | 0.978 |
| Readability.js | 0.947 | 0.914 | 0.982 |

### Office

77 public US-government documents. A language model compared each tool's Markdown with the document's first six pages rendered by LibreOffice, without knowing which tool wrote which, and scored it from 0 to 100. These scores predate the office fixes merged since then. See [bench/office](bench/office).

| Format | parser | anydoc | parser median time | anydoc median time |
|---|---:|---:|---:|---:|
| Word | 79.1 | 76.1 | 4.0 ms | 16.0 ms |
| Excel | 72.3 | 65.8 | 13.2 ms | 55.0 ms |
| PowerPoint | 62.8 | 69.1 | 2.6 ms | 16.5 ms |

## How it works

Each format's reader turns the document into the same blocks: headings, paragraphs, lists, tables and images. One renderer writes those blocks as Markdown, so a table looks the same whether it came from a PDF or a spreadsheet. For PDF, parser reads positioned text with [pdf_oxide](https://crates.io/crates/pdf_oxide), finds columns and tables from the page layout, puts the text in reading order, and picks headings from the document's font sizes.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked --all-features
```

The TypeScript and Python packages have their own tests, and CI runs every suite on each pull request. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to contribute. [SECURITY.md](SECURITY.md) explains how to report a document that crashes or hangs parser.

## License

[MIT](LICENSE). The Stophy name and logo are covered by [TRADEMARK.md](TRADEMARK.md).
