# @stophy/parser

<p>
  <a href="https://www.npmjs.com/package/@stophy/parser"><img src="https://img.shields.io/npm/v/@stophy/parser.svg" alt="npm"></a>
  <a href="https://github.com/stophydotdev/parser/actions/workflows/checks.yml"><img src="https://github.com/stophydotdev/parser/actions/workflows/checks.yml/badge.svg" alt="checks"></a>
  <a href="https://github.com/stophydotdev/parser/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT licensed"></a>
</p>

Documents into page-numbered Markdown an AI tool can cite, in Node.js, Bun and browsers. It is the Rust [parser](https://github.com/stophydotdev/parser) library compiled to WebAssembly: no native build, no models, no network.

```sh
npm install @stophy/parser
```

Node.js 22.12 or later, Bun, or a browser with WebAssembly and ES modules. No postinstall step.

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"), { pages: { start: 2, end: 4 } });
for (const page of document.pages) {
  console.log(page.number, page.markdown);
}
```

`parse` takes a `Uint8Array`, a Node.js `Buffer`, an `ArrayBuffer` or a `Blob`, and finds the format from the bytes: PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, and ZIP, tar and web archives. The first call loads the engine and later calls reuse it.

## Read a web page

```ts
const html = await (await fetch("https://example.org/article")).arrayBuffer();
const article = await parse(html, {
  baseUrl: "https://example.org/article",
  excludeTags: [".newsletter", "aside"],
  formats: ["html"],
});
console.log(article.metadata.title, article.pages[0].markdown);
```

## Chunk for retrieval

```ts
const { chunks = [] } = await parse(bytes, { chunkChars: 1500 });
for (const chunk of chunks) console.log(chunk.firstPage, chunk.lastPage, chunk.headings);
```

## Find the pages that need OCR

```ts
const { pages } = await parse(bytes);
const scanned = pages.filter((page) => page.ocr === "needed").map((page) => page.number);
```

A web page that is a JavaScript application comes back with `render: "needed"`.

## Keep a server responsive

`parse` runs on the thread that calls it. In a browser, call it from a Web Worker so the page stays responsive.

On a server, `parse` blocks the event loop while it converts, so one large upload delays every other request. Run it in a pool of worker threads instead. Each worker loads its own copy of the engine and converts one document at a time, so memory grows with the pool.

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

## Options

| Option | Type | Effect |
|---|---|---|
| `pages` | `{ start: number; end: number }` | Converts only this page range. Pages count from 1 and the range includes both ends. A range that runs past the last page stops there. |
| `inputFormat` | `Format` | Reads the bytes as this format instead of detecting it. Use it for CSV and TSV, which have no signature to detect. |
| `contentType` | `string` | The `Content-Type` header the bytes came with, such as `text/html; charset=windows-1251`. It marks the bytes as a web page and names their character set. A raw HTTP response's own `Content-Type` wins. |
| `formats` | `OutputFormat[]` | `"html"` adds each HTML page as cleaned HTML in `page.html`. `"rawHtml"` adds the HTML as it came in, in `page.rawHtml`. Markdown, links and images always come back. |
| `baseUrl` | `string` | The page's address, used to resolve relative links and images. |
| `onlyMainContent` | `boolean` | `true` by default, so an HTML page converts without its menus, headers and footers. `false` converts the whole page. |
| `includeTags` | `string[]` | CSS selectors for the parts of an HTML page to convert. They replace main-content detection. |
| `excludeTags` | `string[]` | CSS selectors for parts of an HTML page to leave out. |
| `chunkChars` | `number` | Also returns `chunks` of at most this many characters. A table split across chunks repeats its header. |
| `images` | `"link" \| "inline" \| "omit"` | How web pages write images. `"link"`, the default, writes `![alt](address)` for images with an address. `"inline"` also keeps inline `data:` images. `"omit"` leaves images out. |
| `maxOutputBytes` | `number` | Rejects once the parsed page or the returned text would pass this many bytes. |
| `attributes` | `{ selector: string; attribute: string }[]` | Reads an attribute from every element a selector matches in the converted content, into `document.attributes`. |

Selectors take any CSS selector a browser's `querySelectorAll` accepts, such as `div[data-role=body]:not(.ad)`, except pseudo-classes that depend on state, such as `:hover`, and `:is()`, `:where()` and `:has()`, which reject.

## Errors

`parse` rejects with an `Error` when it cannot convert a document. The message says why, for example `page 9 is outside a document with 6 pages`. The causes are an unreadable document, a password-protected PDF or Office file, an old binary Office file (`.doc`, `.xls`, `.ppt`), a page range that starts after the last page, a document over the size, nesting or decompression limits, output over `maxOutputBytes`, an unknown option or format, and an unsupported selector.

## Types

The package exports every type.

```ts
interface Document {
  totalPages: number;   // pages in the document, including pages outside `pages`
  pages: Page[];
  metadata: Metadata;
  links: Link[];        // each address in the Markdown once
  images: Image[];      // each image address in the Markdown once
  outline: Heading[];
  chunks?: Chunk[];     // present when `chunkChars` is set
  attributes?: { selector: string; attribute: string; values: string[] }[];
  truncated: boolean;   // a limit, or an unreadable file in an archive, left out part of the document
}

interface Page {
  number: number;       // the PDF page, page break, slide or sheet, counting from 1
  markdown: string;
  html?: string;        // present when `formats` has "html"
  rawHtml?: string;     // present when `formats` has "rawHtml"
  ocr?: "needed";       // a scanned PDF page: images, and no text or only a header, footer or page number
  render?: "needed";    // a web page that needs a browser to show its content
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

## Quality

On the 181 pages of the article extraction benchmark parser scores F1 0.980, against 0.970 for the next extractor, and on 200 PDFs of opendataloader-bench it scores 0.928 overall, against 0.907. Both ran on parser 0.3.0 (commit `9dd4cf7`) on an Intel Core i5-10310U; tables and commands are in the [repository README](https://github.com/stophydotdev/parser#performance).

[Repository](https://github.com/stophydotdev/parser) · [Report a bad conversion](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml) · MIT licensed.
## Build from source

Install the Rust `wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.130, and Node.js 22.18 or later. Then run these commands in `bindings/wasm`:

```sh
npm ci
npm run build          # writes the engine and the TypeScript entry points to dist/
npm test               # type-checks with tsc, then runs the tests in Node.js
npm run test:bun       # runs the same tests in Bun
npm run test:browser   # converts a PDF in headless Chromium
```

## License

MIT
