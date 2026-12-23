# stophy-parser

[![crates.io](https://img.shields.io/crates/v/stophy-parser)](https://crates.io/crates/stophy-parser) [![docs.rs](https://img.shields.io/docsrs/stophy-parser)](https://docs.rs/stophy-parser) [![MIT license](https://img.shields.io/badge/license-MIT-blue)](https://github.com/stophydotdev/parser/blob/main/LICENSE)

Converts documents to Markdown for AI tools, one numbered page at a time, with no models and no network.

- **Answers you can cite.** Every page, heading and chunk carries its page number.
- **First on two public benchmarks.** 0.928 on 200 PDFs, against 0.907 for the next engine. F1 0.976 on 181 web pages, against 0.970.
- **Uses every core.** The pages of a PDF, slides and sheets convert in parallel.
- **Says what it could not read.** Scanned pages and JavaScript apps come back marked, so you send only those to OCR or a browser.
- **Made for files you do not trust.** Memory, nesting and unpacked size are bounded.

[Benchmarks](https://github.com/stophydotdev/parser/blob/main/docs/benchmarks.md) has every number, how we measured it and where we lose.

## Quick start

```sh
cargo add stophy-parser
```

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

`parse` finds the format from the bytes and returns a [`Document`]: its pages, metadata, links, images, an outline with each heading's page, and chunks when you ask for them.

It reads PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives. [Formats](https://github.com/stophydotdev/parser/blob/main/docs/guide/formats.md) lists what one page is in each.

## Reading a web page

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

[`page_links`] and [`page_images`] list everything on a web page, not only its main content. [`OutputFormat::PageReferences`] returns both from the same parse.

## Stopping at a deadline

Keep a clone of a [`Stop`], and call `stop()` on it from any thread. The parse returns [`ParseError::Stopped`] at its next check.

```rust,no_run
use std::{thread, time::Duration};
use stophy_parser::{ParseOptions, Stop, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("report.pdf")?;
    let stop = Stop::new();
    let options = ParseOptions { stop: Some(stop.clone()), ..ParseOptions::default() };
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(10));
        stop.stop();
    });
    println!("{} pages", parse(&bytes, options)?.pages.len());
    Ok(())
}
```

## Other functions

- [`page_count`] counts pages without converting them.
- [`decode`] turns a body that is not a document, such as JSON from an API or a `.xml.gz` sitemap, into text. It removes `gzip`, `deflate`, `br` and `zstd`, finds the character set, and refuses past a byte limit you set.

## Limits

- Memory, nesting and unpacked size are limited. A document past a limit returns a [`ParseError`].
- Limits bound memory, not time. A hard deadline needs a process you can kill.
- The readers return errors and do not panic on purpose, but a library they use, such as the PDF reader, still can on a damaged file. A service should catch panics at its boundary.
- `parse` blocks its thread and uses the current Rayon pool. Call it inside `rayon::ThreadPool::install` to choose how many threads it uses.

## Features

| Feature | Default | Adds |
|---|---|---|
| `serialization` | off | `serde::Serialize` on `Document` and the types inside it |

## Documentation

- [Pages](https://github.com/stophydotdev/parser/blob/main/docs/guide/pages.md): page ranges, counting pages, the outline
- [The Markdown you get](https://github.com/stophydotdev/parser/blob/main/docs/guide/output.md): how tables, lists, notes and images are written
- [Web pages](https://github.com/stophydotdev/parser/blob/main/docs/guide/web-pages.md): main content, CSS selectors, links, metadata, feeds and sitemaps
- [Chunks for retrieval](https://github.com/stophydotdev/parser/blob/main/docs/guide/chunks.md): pieces that name their pages and headings
- [Scans and JavaScript pages](https://github.com/stophydotdev/parser/blob/main/docs/guide/scans.md): finding what needs OCR or a browser
- [Formats](https://github.com/stophydotdev/parser/blob/main/docs/guide/formats.md): every format, what one page is, archives, CSV
- [Many documents](https://github.com/stophydotdev/parser/blob/main/docs/guide/many-documents.md): threads, workers, deadlines
- [Untrusted files](https://github.com/stophydotdev/parser/blob/main/docs/guide/untrusted-files.md): limits, and what they do not cover
- [Errors](https://github.com/stophydotdev/parser/blob/main/docs/guide/errors.md): what can fail, and what to do
- [Switching](https://github.com/stophydotdev/parser/blob/main/docs/switching.md) from another converter
- [Benchmarks](https://github.com/stophydotdev/parser/blob/main/docs/benchmarks.md): every number, how we measured it and where we lose
- [llms-full.txt](https://raw.githubusercontent.com/stophydotdev/parser/main/llms-full.txt): all of it in one file, for AI tools
- The other packages: [Python](https://github.com/stophydotdev/parser/blob/main/bindings/python/README.md), [TypeScript](https://github.com/stophydotdev/parser/blob/main/bindings/wasm/README.md) and the [command line](https://github.com/stophydotdev/parser/blob/main/cli/README.md)

Rust 1.100 or later.

## License

MIT. The Stophy name and logo are covered by [TRADEMARK.md](https://github.com/stophydotdev/parser/blob/main/TRADEMARK.md).
