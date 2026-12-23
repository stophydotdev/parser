# parser guide

One page for each task. Each shows Python, TypeScript and Rust.

| Page | What it covers |
|---|---|
| [Quick start](guide/quick-start.md) | Installing, and converting a first document |
| [Pages](guide/pages.md) | Page ranges, counting pages, the outline |
| [The Markdown you get](guide/output.md) | How tables, lists, notes and images are written |
| [Web pages](guide/web-pages.md) | Main content, CSS selectors, links, metadata, feeds and sitemaps |
| [Chunks for retrieval](guide/chunks.md) | Pieces that name their pages and headings |
| [Scans and JavaScript pages](guide/scans.md) | Finding what needs OCR or a browser |
| [Formats](guide/formats.md) | Every format, what one page is, archives, CSV |
| [Many documents](guide/many-documents.md) | Threads, workers, deadlines |
| [Untrusted files](guide/untrusted-files.md) | Limits, and what they do not cover |
| [Errors](guide/errors.md) | What can fail, and what to do |

## Reference

- [Coming from another converter](switching.md): MarkItDown, Docling, PyMuPDF4LLM and Trafilatura
- [Benchmarks](benchmarks.md): every number, how we measured it and where we lose
- Options and types: [Python](../bindings/python/README.md), [TypeScript](../bindings/wasm/README.md), [Rust](https://docs.rs/stophy-parser)
- [Command line](../cli/README.md)
- [Contributing](../CONTRIBUTING.md) and [releasing](releasing.md)

## For AI tools

[`llms.txt`](../llms.txt) is a short map of these pages, with the rules that prevent mistakes. [`llms-full.txt`](../llms-full.txt) is all of them in one file: give it to a coding agent.
