# astra-pdf

**PDF text into Markdown, one page at a time.**

`astra-pdf` turns embedded PDF text into Markdown with the original page numbers. Use it for document search or AI tools that cite their sources. It reads the whole PDF by default and accepts a page range when you only need an excerpt.

## Benchmark

| Pages extracted | Median | p95 |
| --- | ---: | ---: |
| 64 | 131 ms | **417 ms** |
| 100 · first run | 211 ms | 559 ms |
| 100 · repeat | 219 ms | 481 ms |

The 64-page run met the **500 ms p95 target**. The two 100-page runs landed on either side of it.

Each row represents 30 release-mode runs on a four-CPU AMD EPYC cloud host. The benchmark opens a fresh PDF from memory, extracts the selected pages, and builds Markdown. The source document was the 1,337-page U.S. Code, Title 5. [Benchmark PDF](https://www.govinfo.gov/content/pkg/USCODE-2023-title5/pdf/USCODE-2023-title5.pdf)

Run it on your own PDF with `cargo bench --locked --bench extraction -- file.pdf 64`. Omit the ending page to benchmark the whole document.

## How it works

PDF Oxide reads the text and its position on each page. The library uses that layout to assemble readable lines and paragraphs. A scanned page can return empty Markdown, so applications can send it through a separate OCR step.

## Use from TypeScript

Hono runs the local API on Bun. Build the Rust worker, install Hono, then start the server.

```sh
cargo build --release --locked --features cli --bin astra-pdf-cli
bun install --frozen-lockfile
bun run apps/api/src/server.ts
```

The [`@astra-pdf/client` package](packages/client) sends PDF bytes to `POST /extract` and returns page-numbered Markdown. Build and pack it from the repository root.

```sh
bun run --filter @astra-pdf/client build
(cd packages/client && bun pm pack --destination ../../target)
```

In your TypeScript app, install the resulting tarball with `bun add /path/to/target/astra-pdf-client-0.1.0.tgz`.

```ts
import { extractPdf } from "@astra-pdf/client";

const document = await extractPdf(await file.arrayBuffer());
```

To select pages, pass `{ pages: { start: 2, end: 4 } }`. A server-side AI SDK tool can call the same function and forward its abort signal.

## Workspace

- [`apps/api`](apps/api) runs the Hono service on Bun. Set `ASTRA_PDF_BIN` if you deploy the Rust worker outside the default release build directory.
- [`crates/astra-pdf`](crates/astra-pdf) contains the Rust engine, worker, fixtures, and benchmarks.
- [`packages/client`](packages/client) builds the installable TypeScript client.

## Development

The regression test covers whole-document extraction through page 101, page-range selection, and invalid input. Run `cargo test --locked --all-features` and `cargo clippy --all-targets --all-features --locked -- -D warnings`. Run `bun run oxlint --deny-warnings apps/api/src packages/client/src` to check the Hono server and client. The Rust and TypeScript lint settings follow Stophy's configuration.
