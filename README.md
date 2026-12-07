# astra-pdf

**PDF text into Markdown, one page at a time.**

`astra-pdf` turns embedded PDF text into Markdown with the original page numbers. Use it for document search or AI tools that cite their sources. It reads the whole PDF by default and accepts a page range when you only need an excerpt.

## TypeScript

```ts
import { extractPdf } from "@astra-pdf/wasm";

const { pages } = await extractPdf(Bun.file("document.pdf"));
```

[Build and install the package](packages/wasm). It runs Rust in-process in Bun and Node.js. Pass a Blob, ArrayBuffer, or Uint8Array. Add `{ pages: { start: 2, end: 4 } }` to read a range.

## Benchmark

| Runtime | Pages extracted | Median | p95 |
| --- | ---: | ---: | ---: |
| Native Rust | 64 | 131 ms | 417 ms |
| Native Rust | 100 · first run | 211 ms | 559 ms |
| Native Rust | 100 · repeat | 219 ms | 481 ms |
| Bun with WebAssembly | 64 | 162 ms | **452 ms** |
| Bun with WebAssembly | 100 | 266 ms | **498 ms** |

Each row covers 30 extractions from a 1,337-page PDF loaded into memory on a four-CPU AMD EPYC cloud host. The Bun timings start after the module loads and one warm-up extraction. They include the call into WebAssembly and decoding the result. [Benchmark PDF](https://www.govinfo.gov/content/pkg/USCODE-2023-title5/pdf/USCODE-2023-title5.pdf)

Run the native benchmark on your own PDF with `cargo bench --locked --bench extraction -- file.pdf 64`. Omit the ending page to benchmark the whole document.

## How it works

PDF Oxide reads the text and its position on each page. The library uses that layout to assemble readable lines and paragraphs. A scanned page can return empty Markdown, so applications can send it through a separate OCR step.

## HTTP API

Hono runs the local API on Bun. Build the Rust worker, install Hono, then start the server.

```sh
cargo build --release --locked --features cli --bin astra-pdf-cli
bun install --frozen-lockfile
bun run apps/api/src/server.ts
```

The [`@astra-pdf/client` package](packages/client) wraps `POST /extract` for apps that call the service over HTTP.

## Workspace

- [`apps/api`](apps/api) runs the Hono service on Bun. Set `ASTRA_PDF_BIN` if you deploy the Rust worker outside the default release build directory.
- [`crates/astra-pdf`](crates/astra-pdf) contains the Rust engine, worker, fixtures, and benchmarks.
- [`packages/client`](packages/client) builds the TypeScript HTTP client.
- [`crates/astra-pdf-wasm`](crates/astra-pdf-wasm) connects the Rust engine to WebAssembly.
- [`packages/wasm`](packages/wasm) packages the WebAssembly engine for direct TypeScript imports.

## Development

The regression test covers whole-document extraction through page 101, page-range selection, and invalid input. Run `cargo test --locked --all-features` and `cargo clippy --all-targets --all-features --locked -- -D warnings`. Run `bun run oxlint --deny-warnings apps/api/src packages/client/src packages/wasm/src` to check the Hono server and client. The Rust and TypeScript lint settings follow Stophy's configuration.
