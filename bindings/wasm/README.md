<h1 align="center">@stophy/parser</h1>

<p align="center"><b>Turn any document into Markdown that AI tools can cite by page, in Node.js, Bun and browsers.</b></p>

`@stophy/parser` reads a PDF, web page, Office file, ebook or archive and returns clean Markdown for each page, with the page number a reader sees. It is the Rust [parser](https://github.com/stophydotdev/parser) library compiled to WebAssembly, so it runs inside your process with no native build, no models and no network.

```bash
npm install @stophy/parser
```

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"));
console.log(document.pages[0].markdown);
```

- **Page numbers kept.** Every page comes back with its PDF page, slide, sheet or page-break number.
- **One call for every format.** PDF, HTML, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, JSON, XML, notebooks, subtitles, and ZIP, tar and web archives. The format comes from the bytes.
- **Same package everywhere.** Node.js 22.12 or later and Bun read the engine from the package's files. Browsers fetch it next to the module, and bundlers such as Vite copy it as an asset.
- **Typed.** The package exports every type.

Benchmarks are in [the repository](https://github.com/stophydotdev/parser/blob/main/bench/README.md).

## Convert a document

`parse` takes a `Uint8Array`, a Node.js `Buffer`, an `ArrayBuffer` or a `Blob`. Pass `pages` for a range. The first call loads the engine, and later calls reuse it.

```ts
const document = await parse(bytes, { pages: { start: 2, end: 4 } });
for (const page of document.pages) {
  console.log(page.number, page.markdown);
}
console.log(document.totalPages, document.metadata.title);
```

## Read a web page

By default `parse` keeps the article and drops the menus, headers and footers.

```ts
const html = await (await fetch("https://example.org/article")).arrayBuffer();
const document = await parse(html, {
  baseUrl: "https://example.org/article",
  excludeTags: [".newsletter"],
  formats: ["markdown", "html", "rawHtml"],
});
const page = document.pages[0];
console.log(page.markdown, page.html, page.rawHtml);
console.log(document.links.map((link) => link.url));
```

Set `onlyMainContent: false` to convert the whole page, or `includeTags: ["article"]` to choose the parts yourself.

## Chunk for retrieval

Each chunk starts at a heading, stays under `chunkChars`, and names its first page, last page and the headings above it. A table split across chunks repeats its header.

```ts
const { chunks = [] } = await parse(bytes, { chunkChars: 1500 });
for (const chunk of chunks) {
  console.log(chunk.firstPage, chunk.lastPage, chunk.headings, chunk.text.slice(0, 80));
}
```

## Find scanned pages

A scanned PDF page has images but no text. `parse` returns it empty and marks it, so you send only those pages to OCR.

```ts
const scanned = document.pages.filter((page) => page.ocr === "needed").map((page) => page.number);
```

## Handle errors

`parse` rejects with an `Error` when it cannot convert a document. The message says why, for example `page 9 is outside a document with 6 pages`. The causes are an unreadable document, a page range outside the document, a document over the size, nesting or decompression limits, an unknown option or format, and an unsupported selector.

```ts
try {
  await parse(upload);
} catch (error) {
  console.error((error as Error).message);
}
```

## Run it on a server

`parse` runs on the thread that calls it. On a server, it blocks the event loop while it converts, so one large upload delays every other request. Run it in a pool of worker threads instead. Each worker loads its own copy of the engine and converts one document at a time, so memory grows with the pool. In a browser, call `parse` from a Web Worker for the same reason.

```ts
// parse-worker.ts
import { parentPort } from "node:worker_threads";
import { parse } from "@stophy/parser";

parentPort!.on("message", async ({ id, bytes, options }) => {
  try {
    parentPort!.postMessage({ id, document: await parse(bytes, options) });
  } catch (error) {
    parentPort!.postMessage({ id, error: (error as Error).message });
  }
});
```

```ts
// pool.ts
import { Worker } from "node:worker_threads";
import { availableParallelism } from "node:os";
import type { Document, ParseOptions } from "@stophy/parser";

const workers = Array.from(
  { length: availableParallelism() },
  () => new Worker(new URL("./parse-worker.ts", import.meta.url)),
);
const waiting = new Map<number, { resolve: (document: Document) => void; reject: (error: Error) => void }>();
for (const worker of workers) {
  worker.on("message", ({ id, document, error }) => {
    const call = waiting.get(id)!;
    waiting.delete(id);
    error ? call.reject(new Error(error)) : call.resolve(document);
  });
}

let next = 0;
export function parseInWorker(bytes: Uint8Array, options: ParseOptions = {}): Promise<Document> {
  const id = next++;
  return new Promise((resolve, reject) => {
    waiting.set(id, { resolve, reject });
    workers[id % workers.length].postMessage({ id, bytes, options });
  });
}
```

On an 8-thread machine, 74 concurrent uploads finished in 10.8 s through this pool and in 24.7 s on the event loop. A health check during the load answered within 0.4 s through the pool and stalled for up to 8.5 s on the event loop. The eight workers used about 1 GB of memory, and the event loop used 320 MB.

## Options

| Option | Type | Effect |
|---|---|---|
| `pages` | `{ start: number; end: number }` | Converts only this page range. Pages count from 1 and the range includes both ends. |
| `inputFormat` | `Format` | Reads the bytes as this format instead of detecting it. Use it for CSV and TSV, which have no signature to detect. |
| `formats` | `OutputFormat[]` | `"html"` adds each HTML page as cleaned HTML in `page.html`. `"rawHtml"` adds the HTML as it came in, in `page.rawHtml`. Markdown, links and images always come back. |
| `baseUrl` | `string` | The page's address, used to resolve relative links and images. |
| `onlyMainContent` | `boolean` | `true` by default, so an HTML page converts without its menus, headers and footers. `false` converts the whole page. |
| `includeTags` | `string[]` | CSS selectors for the parts of an HTML page to convert. They replace main-content detection. |
| `excludeTags` | `string[]` | CSS selectors for parts of an HTML page to leave out. |
| `chunkChars` | `number` | Also returns `chunks` of at most this many characters. |

Selectors accept element names, `*`, `#id` and `.class`, joined by spaces and `>`. Any other selector rejects.

## Types

```ts
interface Document {
  totalPages: number;   // pages in the document, including pages outside `pages`
  pages: Page[];
  metadata: Metadata;
  links: Link[];        // each address in the Markdown once
  images: Image[];      // each image address in the Markdown once
  outline: Heading[];
  chunks?: Chunk[];     // present when `chunkChars` is set
}

interface Page {
  number: number;       // the PDF page, page break, slide or sheet, counting from 1
  markdown: string;
  html?: string;        // present when `formats` has "html"
  rawHtml?: string;     // present when `formats` has "rawHtml"
  ocr?: "needed";       // a scanned PDF page, with images but no text
}

interface Metadata {
  title?: string; description?: string; language?: string; author?: string;
  published?: string; modified?: string; siteName?: string; canonicalUrl?: string;
  image?: string; favicon?: string; keywords?: string[];
  tags?: { name: string; content: string }[]; // every <meta> tag of an HTML page
}

interface Link { url: string; text: string }
interface Image { url: string; alt: string }
interface Heading { level: number; text: string; page: number }
interface Chunk { text: string; firstPage: number; lastPage: number; headings: string[] }

type Format =
  | "pdf" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "csv" | "tsv" | "feed" | "html"
  | "epub" | "text" | "markdown" | "json" | "xml" | "subtitles" | "notebook" | "zip" | "tar" | "warc" | "mhtml";

type OutputFormat = "markdown" | "html" | "rawHtml" | "links" | "images";
```

## Build from source

Install the Rust `wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.130, and Node.js 22.18 or later. Then run these commands in `bindings/wasm`:

```bash
npm ci
npm run build          # writes the engine and the TypeScript entry points to dist/
npm test               # type-checks with tsc, then runs the tests in Node.js
npm run test:bun       # runs the same tests in Bun
npm run test:browser   # converts a PDF in headless Chromium
```

## License

MIT
