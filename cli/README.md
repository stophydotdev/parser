# parser

Converts a document to Markdown or JSON on stdout. It is the command-line tool of [parser](../README.md), and takes the library's options.

## Quick start

With Rust 1.100 or later:

```sh
cargo install --git https://github.com/stophydotdev/parser --locked parser-cli
parser report.pdf > report.md
```

It reads a file, or stdin with `-`, and finds the format from the bytes, not the file name.

## Examples

```sh
parser report.pdf > report.md                # Markdown, pages separated by a blank line
parser --pages 2-4 slides.pptx               # pages 2 to 4
parser --input-format csv export.txt         # read as CSV instead of detecting the format
cat report.pdf | parser -                    # read stdin
parser --page-count report.pdf               # the number of pages, without converting them
```

Web pages:

```sh
parser --base-url https://example.org/article page.html
parser --include-tags article --exclude-tags ".newsletter, aside" page.html
parser --only-main-content false page.html   # the whole page, with menus and footers
curl -s https://example.org/article | parser --base-url https://example.org/article -
```

JSON, for scripts:

```sh
parser --json report.pdf                         # pages, metadata, links, images, outline
parser --json --chunks 1500 book.epub            # adds chunks
parser --json --formats html,rawHtml page.html   # adds each page's cleaned HTML and raw HTML
parser --json report.pdf | jq -r '.pages[] | select(.ocr == "needed") | .number'   # scanned pages
```

## Options

| Option | Effect |
|---|---|
| `--pages <a-b>` | Converts pages a through b. `--pages 3` converts one page. |
| `--input-format <name>` | Reads the input as this format instead of detecting it. The names are `pdf`, `docx`, `xlsx`, `pptx`, `odt`, `ods`, `odp`, `rtf`, `csv`, `tsv`, `feed`, `html`, `epub`, `txt`, `md`, `json`, `xml`, `srt`, `vtt`, `ipynb`, `zip`, `tar`, `warc` and `mhtml`. |
| `--content-type <value>` | The `Content-Type` header the input came with, such as `text/html; charset=windows-1251`. It marks the input as a web page and names its character set. A raw HTTP response's own `Content-Type` wins. |
| `--formats <list>` | A comma-separated list. `html` adds each HTML page's cleaned HTML, and `rawHtml` adds its HTML as it came in. Both show with `--json`. Markdown, links and images always come back. |
| `--base-url <url>` | The page's address, used to resolve relative links and images. |
| `--only-main-content <bool>` | `true` by default. `false` converts the whole HTML page. |
| `--include-tags <css>` | Converts only the parts of an HTML page that match the selector. Repeatable. |
| `--exclude-tags <css>` | Leaves out the parts of an HTML page that match the selector. Repeatable. |
| `--chunks <chars>` | Also returns chunks of at most this many characters. A table split across chunks repeats its header. They show with `--json`. |
| `--images <mode>` | How web pages write images: `link`, the default, `inline` to keep `data:` images too, or `omit`. |
| `--attribute <css@name>` | Reads the attribute `name` of every element the selector matches, such as `a.download@href`. Repeatable. The values show with `--json`. |
| `--max-output-bytes <n>` | Fails once the parsed page or the output would pass this size. |
| `--json` | Prints the whole result as JSON. |
| `--page-count` | Prints only the number of pages that `totalPages` would report, reading as little as the format allows. A PDF counts its page tree without reading any page. |
| `-h`, `--help` | Prints the options. |

## JSON

`--json` prints one object with these fields:

| Field | Contents |
|---|---|
| `totalPages` | The number of pages in the document, including pages outside `--pages`. |
| `pages` | Each page's `number` and `markdown`. A page also has `html` and `rawHtml` when `--formats` asks for them, and `"ocr": "needed"` when it is a scanned PDF page with no text, or whose only text is a header, footer or page number. |
| `metadata` | The title, author, dates and other fields the document declares. A field is present only when the document has it. |
| `links`, `images` | Each address in the Markdown once, with its link text or alt text. |
| `outline` | Every heading with its `level`, `text` and `page`. |
| `chunks` | With `--chunks`, each chunk's `text`, `firstPage`, `lastPage` and the `headings` above it. |
| `attributes` | With `--attribute`, each query's `selector`, `attribute` and `values`. |
| `entries` | For RSS, Atom and sitemaps, each item or address with its `url`, `title`, `updated` date as written, and `isSitemap` for the sitemaps a sitemap index lists. |
| `truncated` | `true` when a limit left part of the document out, such as files past the 10,000th in an archive. |

## Exit status

0 when it converted the document. 1 when it could not, or an option is wrong, with the reason on stderr: `parser: slides.pptx: page 9 is outside a document with 6 pages`. [Errors](../docs/guide/errors.md) lists what to do.

## Documentation

The [guide](../docs/README.md) has a page for each task, and most show the command.

## License

MIT
