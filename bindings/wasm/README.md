# parser-wasm

Convert documents to page-cited Markdown in-process from Bun or Node.js. The package returns the detected format, the document's title, the total page count, and each page's Markdown with its original page number and whether it needs OCR.

```ts
import { readFile } from "node:fs/promises";
import { parse } from "parser-wasm";

const { format, title, pages } = await parse(await readFile("document.pdf"));
```

Pass a Blob, ArrayBuffer, or Uint8Array. In Node.js, pass the Buffer returned by `readFile`. To select a one-based inclusive range, pass `{ pages: { start: 2, end: 4 } }`. For a web page, `baseUrl` resolves relative links, `mainContent: false` keeps the whole page, and `links: true` fills `links` with every link on it. Extraction runs on the calling thread.

## Build and pack

Install the Rust `wasm32-unknown-unknown` target and wasm-bindgen CLI 0.2.130. From the repository root, run:

```sh
npm ci --prefix bindings/wasm
npm run --prefix bindings/wasm build
(cd bindings/wasm && npm pack --pack-destination ../../target)
```

Install the resulting tarball into your app with `npm install /path/to/target/parser-wasm-0.1.0.tgz`.
