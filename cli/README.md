# parser

Documents into page-cited Markdown for AI tools, from the command line. Any document in, Markdown or JSON out: the Rust [`stophy-parser`](../README.md) library with a thin front, so it reads every format the library reads and takes the same options.

## Features

- **Every format, one command:** PDF, HTML and HTTP responses, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, RSS/Atom/sitemaps, EPUB, text, Markdown, JSON, XML, subtitles, notebooks, ZIP, tar and gzip, WARC and MHTML. The format comes from the bytes, not the file name.
- **Pipes:** reads a file or stdin (`-`), writes Markdown or JSON to stdout, errors to stderr.
- **Cites its pages:** every page keeps the number a reader sees, and `--json` returns each one with metadata, links, images, the heading outline and, on request, cited chunks.
- **Fast and safe:** about 3 ms per document on the PDF benchmark; memory, nesting and decompressed size are bounded, so a hostile file exits with an error instead of hanging.

## Benchmark

| Benchmark | parser | Next best |
|---|---:|---:|
| PDF, [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) (200 PDFs), overall | **0.928** | 0.907 (opendataloader hybrid) |
| PDF tables (TEDS) | 0.927 | **0.928** (opendataloader hybrid) |
| HTML to Markdown, main-content extraction, [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark) (181 pages), F1 | **0.980** | 0.970 (rs-trafilatura) |

Method and every engine's scores: [the repository README](../README.md#benchmarks).

## Install

From a checkout of the repository, with a Rust toolchain:

```sh
cargo install --path cli
```

## Usage

```sh
parser report.pdf > report.md         # Markdown on stdout, pages separated by a blank line
parser --pages 3 slides.pptx          # one page
parser --pages 2-4 slides.pptx        # pages 2 to 4
parser --input-format csv export.txt  # read as CSV instead of detecting the format
cat report.pdf | parser -             # read stdin
```

HTML:

```sh
parser --base-url https://news.example/a page.html                  # resolve relative links and images
parser --include-tags article --exclude-tags ".newsletter, aside" page.html   # choose what converts
parser --only-main-content false page.html                                    # the whole page, not only the article
curl -s https://news.example/a | parser --base-url https://news.example/a -
```

The whole result as JSON, for scripts and AI tools:

```sh
parser --json report.pdf                # pages, metadata, links, images, outline
parser --json --chunks 1500 book.epub   # adds cited chunks
parser --json --formats html,rawHtml page.html   # adds each page's cleaned HTML and its HTML as sent
parser --json report.pdf | jq -r '.pages[] | select(.ocr == "needed") | .number'   # scanned pages to OCR
```

## Options

| Option | What it does |
|---|---|
| `--pages <a-b>` | Converts pages a through b, or one page: `--pages 3`. |
| `--input-format <name>` | Reads the input as `pdf`, `docx`, `xlsx`, `pptx`, `odt`, `ods`, `odp`, `rtf`, `csv`, `tsv`, `feed`, `html`, `epub`, `txt`, `md`, `json`, `xml`, `srt`, `vtt`, `ipynb`, `zip`, `tar`, `warc` or `mhtml` instead of detecting it. |
| `--base-url <url>` | The web page's address, for resolving relative links and images. |
| `--formats <list>` | What to return, comma-separated, by the names the Stophy API uses: `html` adds each HTML page's cleaned HTML and `rawHtml` its HTML as sent, both shown with `--json`. `markdown`, `links` and `images` always come back. |
| `--only-main-content <bool>` | `true` by default. `false` converts the whole HTML page, not just its main content. |
| `--include-tags <css>` | Converts only HTML page parts matching the selector. Repeatable. |
| `--exclude-tags <css>` | Leaves out HTML page parts matching the selector. Repeatable. |
| `--chunks <chars>` | Also splits the Markdown into cited chunks of at most that many characters, shown with `--json`. |
| `--json` | Prints the whole result as JSON. |
| `-h`, `--help` | Shows the options. |

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`.

## JSON output

```jsonc
{
  "totalPages": 14,                       // every page, including those outside --pages
  "pages": [
    { "number": 1, "markdown": "# Annual report\n\n…" },
    { "number": 9, "markdown": "", "ocr": "needed" }       // a scanned page
  ],
  "metadata": { "title": "Annual report 2025", "author": "Ana Diaz", "published": "2025-03-03" },
  "links": [{ "url": "https://example.com/rules", "text": "watering limits" }],
  "images": [{ "url": "https://example.com/chart.png", "alt": "Revenue by year" }],
  "outline": [{ "level": 2, "text": "Results", "page": 3 }],
  "chunks": [{ "text": "## Results\n\n…", "firstPage": 3, "lastPage": 4, "headings": ["Annual report", "Results"] }]
}
```

`html` and `rawHtml` appear on pages with `--formats html,rawHtml`, `chunks` with `--chunks`, and metadata fields only when the document has them.

## Exit status

| Status | Meaning |
|---|---|
| 0 | converted |
| 1 | the document could not be converted, or an option was wrong; the reason is on stderr, e.g. `parser: slides.pptx: page 9 is outside a document with 6 pages` |

## License

MIT
