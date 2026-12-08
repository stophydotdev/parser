# parser-wasm

Run the Rust document-to-Markdown converter in-process from Bun or Node.js. It reads every format the library reads and returns the same result: pages with their original numbers, metadata, links, images, outline and, when asked, cleaned HTML and cited chunks.

```ts
import { readFile } from "node:fs/promises";
import { extract } from "parser-wasm";

const { pages, metadata, links } = await extract(await readFile("report.pdf"));

const page = await extract(await readFile("page.html"), {
  baseUrl: "https://news.example/2024/03/rain",
  exclude: [".newsletter", "aside"],
  cleanedHtml: true,
  chunkChars: 1500,
});
```

Pass a Blob, ArrayBuffer, or Uint8Array. In Node.js, pass the Buffer returned by `readFile`. The options are those of the Rust `ExtractOptions`, in camelCase: `pages` takes a one-based inclusive range such as `{ start: 2, end: 4 }`, and `format` reads the bytes as a named format, such as `"csv"`, instead of detecting it. A page that needs OCR, such as a scanned PDF page, has `ocr: "needed"`. Extraction runs on the calling thread.

`extractPdf` is the same function under its earlier name.

## Build and pack

Install the Rust `wasm32-unknown-unknown` target and wasm-bindgen CLI 0.2.130. From the repository root, run:

```sh
npm ci --prefix bindings/wasm
npm run --prefix bindings/wasm build
(cd bindings/wasm && npm pack --pack-destination ../../target)
```

Install the resulting tarball into your app with `npm install /path/to/target/parser-wasm-0.1.0.tgz`.
