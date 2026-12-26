# stophy-parser

Documents into page-numbered Markdown an AI tool can cite. PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB and archives, in Rust, with no models and no network.

```sh
cargo add stophy-parser
```

Rust 1.100 or later.

```rust,no_run
use stophy_parser::{Ocr, ParseOptions, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("report.pdf")?;
    let options = ParseOptions { pages: Some(2..=4), ..ParseOptions::default() };
    let document = parse(&bytes, options)?;
    for page in &document.pages {
        println!("page {}\n{}", page.number, page.markdown);
        if page.ocr == Ocr::Needed {
            println!("page {} is a scan: send it to OCR", page.number);
        }
    }
    Ok(())
}
```

`parse` finds the format from the bytes and returns a `Document`: its `pages` with their numbers, `metadata`, `links`, `images`, an `outline` with each heading's page, `chunks` for retrieval, and `total_pages`.

## Read a web page

```rust,no_run
use stophy_parser::{ParseOptions, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let html = std::fs::read("article.html")?;
    let options = ParseOptions {
        base_url: Some("https://example.org/article".into()),
        exclude_tags: vec![".newsletter".into(), "aside".into()],
        chunk_chars: Some(1500),
        ..ParseOptions::default()
    };
    let document = parse(&html, options)?;
    println!("{:?} {}", document.metadata.title, document.chunks.len());
    Ok(())
}
```

`page_links` lists every link on a web page. `page_count` counts pages without converting them. `decode` turns a body that isn't a document, such as JSON from an API or a `.xml.gz` sitemap, into text: it removes `gzip`, `deflate`, `br` and `zstd` codings, finds the character set, and refuses past a byte limit you set. A `Stop` you clone and call `stop()` on from any thread ends a parse with `ParseError::Stopped`, for deadlines.

## Features

| Feature | Default | Adds |
|---|---|---|
| `serialization` | off | `serde::Serialize` on `Document` and the types inside it |

## Bounded

Every document is untrusted. Memory, nesting depth and decompressed size are limited, and a document that breaks a limit returns a `ParseError` instead of growing without bound. The readers return errors rather than panicking. The PDF library underneath can panic on a damaged file, which comes back as `ParseError::InvalidPdf`, except on WebAssembly or in a build with `panic = "abort"`, where it ends the process.

Limits bound memory, not time. A `Stop` ends a parse at its next check, not at once, so a hard deadline needs a separate process the caller can kill. Pages and sheets are converted on the current Rayon thread pool; run `parse` inside `rayon::ThreadPool::install` to choose how many threads it uses.

## Quality

On the 200 PDFs of opendataloader-bench parser scores 0.931 overall, against 0.907 for the next engine. On the 181 pages of the article extraction benchmark it scores F1 0.979, against 0.970. Tables, speed and commands are in the [repository README](https://github.com/stophydotdev/parser#performance).

The [repository](https://github.com/stophydotdev/parser) also has the TypeScript package `@stophy/parser`, the Python package `stophy-parser` and the command-line tool. MIT licensed.
