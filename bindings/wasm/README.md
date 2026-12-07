# parser-wasm

Run Rust PDF-to-Markdown extraction in-process from Bun or Node.js. The package returns the total page count and Markdown with original page numbers.

```ts
import { readFile } from "node:fs/promises";
import { extractPdf } from "parser-wasm";

const { pages } = await extractPdf(await readFile("document.pdf"));
```

Pass a Blob, ArrayBuffer, or Uint8Array. In Node.js, pass the Buffer returned by `readFile`. To select a one-based inclusive range, pass `{ pages: { start: 2, end: 4 } }`. Extraction runs on the calling thread.

## Build and pack

Install the Rust `wasm32-unknown-unknown` target and wasm-bindgen CLI 0.2.130. From the repository root, run:

```sh
npm ci --prefix bindings/wasm
npm run --prefix bindings/wasm build
(cd bindings/wasm && npm pack --pack-destination ../../target)
```

Install the resulting tarball into your app with `npm install /path/to/target/parser-wasm-0.1.0.tgz`.
