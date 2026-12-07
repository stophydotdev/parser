# parser

**PDF text into Markdown, one page at a time.**

`parser` turns embedded PDF text into Markdown with the original page numbers. Use it for document search or AI tools that cite their sources. It reads the whole PDF by default and accepts a page range when you only need an excerpt.

## TypeScript

```ts
import { readFile } from "node:fs/promises";
import { extractPdf } from "parser-wasm";

const { pages } = await extractPdf(await readFile("document.pdf"));
```

[Build and install the package](bindings/wasm). It runs Rust in-process in Bun and Node.js. Pass a Blob, ArrayBuffer, or Uint8Array. Add `{ pages: { start: 2, end: 4 } }` to read a range.

## AI SDK tool

In your app, install `ai` and `zod` alongside `parser-wasm`. Attach the PDF to the tool so the model selects pages from that document.

```ts
import { readFile } from "node:fs/promises";
import { extractPdf } from "parser-wasm";
import { tool } from "ai";
import { z } from "zod";

const pdf = await readFile("document.pdf");
const tools = {
  readPdf: tool({
    description: "Read a page range from the attached PDF.",
    inputSchema: z.object({
      start: z.number().int().positive(),
      end: z.number().int().positive(),
    }),
    execute: (pages) => extractPdf(pdf, { pages }),
  }),
};
```

Pass `tools` to `generateText` or `streamText`. The tool returns the original page numbers and Markdown.

## Benchmark

| Runtime | Pages extracted | Median | p95 |
| --- | ---: | ---: | ---: |
| Native Rust | 64 | 72 ms | 83 ms |
| Native Rust | 100 | 130 ms | 142 ms |
| Native Rust | 1,337 · whole document | 1,145 ms | 1,263 ms |
| Bun with WebAssembly | 64 | 283 ms | 304 ms |
| Bun with WebAssembly | 100 | 454 ms | 495 ms |

Each row covers 30 extractions from a 1,337-page PDF loaded into memory on a four-CPU AMD EPYC 7713 cloud host. Native Rust extracts pages in parallel across the four cores. WebAssembly has no threads, so it extracts one page at a time. The Bun timings start after the module loads and one warm-up extraction. They include the call into WebAssembly and decoding the result. [Benchmark PDF](https://www.govinfo.gov/content/pkg/USCODE-2023-title5/pdf/USCODE-2023-title5.pdf)

Run the native benchmark on your own PDF with `cargo bench --locked --bench extraction -- file.pdf 64`. Omit the ending page to benchmark the whole document.

## How it works

PDF Oxide reads the text and its position on each page. The library uses that layout to assemble readable lines and paragraphs. A scanned page can return empty Markdown, so applications can send it through a separate OCR step.

## Workspace

- [`src`](src) contains the Rust engine. [`src/pdf`](src/pdf) reads each page in stages: text spans, lines, tables, headings, then blocks that [`src/render.rs`](src/render.rs) writes as Markdown.
- [`bindings/wasm`](bindings/wasm) packages the engine as WebAssembly for direct TypeScript imports.
- [`tests`](tests) and [`benches`](benches) hold the regression test and the speed benchmark.
- [`bench/score.sh`](bench/score.sh) scores the engine on the [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) corpus for reading order, tables, and headings.

## Development

The regression test covers whole-document extraction through page 101, page-range selection, and invalid input. Score quality changes with `bench/score.sh path/to/opendataloader-bench`. Run `cargo test --locked --all-features` and `cargo clippy --all-targets --all-features --locked -- -D warnings`. The TypeScript package build checks types and emits declarations. The Rust lint settings follow Stophy's configuration.
