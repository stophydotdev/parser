# @stophy/parser

Documents into page-cited Markdown for AI tools, in Node.js, Bun and browsers. The Rust [parser](https://github.com/stophydotdev/parser) compiled to WebAssembly: one `parse` call reads PDF, HTML, Office, OpenDocument, EPUB, archives and more, in-process, with no native build, no models and no network.

## Features

- **Every format, one call:** PDF, HTML and HTTP responses, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, RSS/Atom/sitemaps, EPUB, text, Markdown, JSON, XML, subtitles, notebooks, ZIP, tar and gzip, WARC and MHTML. The format comes from the bytes, not the file name.
- **Cites its pages:** every page keeps the number a reader sees (PDF page, page break, slide, sheet), so an AI tool can quote page 14 and be right.
- **Ready for retrieval:** metadata, links, images, a heading outline, and cited chunks within your size limit, where a long table repeats its header in every chunk.
- **Scanned pages flagged:** a PDF page with images but no text comes back with `ocr: "needed"`, so only that page goes to OCR.
- **Safe on untrusted files:** memory, nesting and decompressed size are bounded; a hostile document rejects with an error instead of hanging the process.
- **Runs anywhere JavaScript does:** the same package in Node.js, Bun and browsers, fully typed.

## Benchmark

| Benchmark | parser | Next best |
|---|---:|---:|
| PDF, [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) (200 PDFs), overall | **0.928** | 0.907 (opendataloader hybrid) |
| PDF tables (TEDS) | 0.927 | **0.928** (opendataloader hybrid) |
| HTML to Markdown, main-content extraction, [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark) (181 pages), F1 | **0.980** | 0.970 (rs-trafilatura) |

Scores are from the native library; the WebAssembly build produces the same Markdown. Method and every engine's scores: [the repository README](https://github.com/stophydotdev/parser#benchmarks).

## Install

```sh
npm install @stophy/parser
bun add @stophy/parser
```

No native build and no postinstall step: the engine is a WebAssembly file inside the package. Node.js 22.12 or later.

## API

### `parse(input: Uint8Array | ArrayBuffer | Blob, options?: ParseOptions): Promise<Document>`

Converts a document to Markdown, one page at a time. The first call loads the engine; later calls reuse it.

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"));
console.log(document.totalPages);            // 14
console.log(document.pages[0].number);       // 1
console.log(document.pages[0].markdown);     // "# Annual report\n\nRevenue grew…"
console.log(document.metadata.title);        // "Annual report 2025"
console.log(document.outline[1]);            // { level: 2, text: "Results", page: 3 }
console.log(document.pages.filter((page) => page.ocr === "needed").map((page) => page.number)); // [9]
```

An HTML page, with its address and retrieval chunks:

```ts
const html = await (await fetch("https://news.example/a")).arrayBuffer();
const article = await parse(html, {
  baseUrl: "https://news.example/a", // resolves relative links and images
  excludeTags: [".newsletter", "aside"], // leaves these out
  formats: ["html", "rawHtml"],          // also returns cleaned HTML and the HTML as sent
  chunkChars: 1500,                      // also returns cited chunks
});
console.log(article.metadata.author);      // "Ana Diaz"
console.log(article.links[0]);             // { url: "https://news.example/rules", text: "watering limits" }
console.log(article.chunks?.[0].headings); // ["Rain returns to the valley"]
```

A page range, or a format the bytes cannot show:

```ts
const slides = await parse(deck, { pages: { start: 2, end: 4 } });
const table = await parse(bytes, { inputFormat: "csv" });
```

### Options

| Option | Type | What it does |
|---|---|---|
| `pages` | `{ start: number; end: number }` | Converts only this one-based, inclusive page range. `totalPages` still counts every page. |
| `inputFormat` | `Format` | Reads the bytes as this format instead of detecting it. CSV and TSV have no magic bytes, so say so when you know. |
| `baseUrl` | `string` | The web page's address, used to resolve relative links and images. |
| `formats` | `OutputFormat[]` | What to return, by the names the Stophy API uses: `"html"` writes each HTML page as cleaned, semantic HTML in `page.html`, and `"rawHtml"` writes its HTML as sent in `page.rawHtml`. Markdown, links and images always come back, so `"markdown"`, `"links"` and `"images"` change nothing. |
| `onlyMainContent` | `boolean` | `true` by default: converts only an HTML page's main content. `false` converts the whole page. |
| `includeTags` | `string[]` | CSS selectors for the parts of an HTML page to convert; replaces main-content detection. |
| `excludeTags` | `string[]` | CSS selectors for parts of an HTML page to leave out. |
| `chunkChars` | `number` | Also splits the Markdown into `chunks` of at most this many characters. |

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`; anything else rejects.

### Errors

`parse` rejects with an `Error` whose message says why: a document that cannot be read, a page range outside the document, a document over the size, nesting or decompression limits, an unknown option or format, or an unsupported selector.

```ts
try {
  await parse(deck, { pages: { start: 9, end: 9 } });
} catch (error) {
  console.log((error as Error).message); // "page 9 is outside a document with 6 pages"
}
```

## Types

Every type is exported:

```ts
type Format =
  | "pdf" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "csv" | "tsv" | "feed" | "html"
  | "epub" | "text" | "markdown" | "json" | "xml" | "subtitles" | "notebook" | "zip" | "tar" | "warc" | "mhtml";

interface Document {
  totalPages: number;   // every page, including those outside `pages`
  pages: Page[];
  metadata: Metadata;
  links: Link[];        // each address in the Markdown once
  images: Image[];      // images with an address, each once
  outline: Heading[];   // every heading with its page
  chunks?: Chunk[];     // when `chunkChars` asks for them
}

interface Page {
  number: number;       // the number a reader sees: PDF page, page break, slide, sheet
  markdown: string;
  html?: string;        // when `formats` has "html"
  rawHtml?: string;     // when `formats` has "rawHtml"
  ocr?: "needed";       // a scanned page: images but no text
}

interface Metadata {
  title?: string; description?: string; language?: string; author?: string;
  published?: string; modified?: string; siteName?: string; canonicalUrl?: string;
  image?: string; favicon?: string; keywords?: string[];
  tags?: { name: string; content: string }[]; // every <meta> tag of an HTML page
}

interface Link { url: string; text: string }
interface Image { url: string; alt: string }
interface Heading { level: number; text: string; page: number } // level 1 for `#` through 6
interface Chunk { text: string; firstPage: number; lastPage: number; headings: string[] }
```

## Runtimes

| Runtime | Version | How the engine loads |
|---|---|---|
| Node.js | 22.12 or later | read from the package's files; `import` and `require` both work |
| Bun | current | read from the package's files |
| Browsers | with WebAssembly and ES modules | fetched from `new URL("./engine_bg.wasm", import.meta.url)`; bundlers that follow that pattern, such as Vite, copy it as an asset |

Extraction runs on the calling thread. In a browser, convert large documents in a Web Worker to keep the page responsive.

### Servers

On a server, `parse` blocks the event loop while it converts, so one large upload stalls every other request. Run it in a pool of worker threads instead. Each worker loads its own copy of the engine and converts one document at a time, so memory grows with the pool:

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

On an 8-thread machine, 74 concurrent uploads of PDFs, office files and web pages finished in 10.8 s through the pool against 24.7 s on the event loop, a health check stayed under 0.4 s instead of stalling for 8.5 s, and the eight workers used about 1 GB against 320 MB.

## Build from source

Install the Rust `wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.130 and Node.js 22.18 or later. From `bindings/wasm`:

```sh
npm ci
npm run build          # dist/: the engine, its WebAssembly and the TypeScript entry points
npm test               # types with tsc --strict, then node --test
npm run test:bun       # the same tests under Bun
npm run test:browser   # converts a PDF in headless Chromium; pass another browser binary after --
```

## License

MIT
