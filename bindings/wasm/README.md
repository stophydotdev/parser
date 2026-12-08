# @stophy/parser

Documents into page-cited Markdown for AI tools: PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles, notebooks, web archives, and ZIP and tar archives. The Rust [parser](https://github.com/stophydotdev/parser) compiled to WebAssembly: it runs in-process in Node.js, Bun and browsers, with no native build, no models and no network.

```sh
npm install @stophy/parser
```

```ts
import { readFile } from "node:fs/promises";
import { extract } from "@stophy/parser";

const { pages, metadata, outline } = await extract(await readFile("report.pdf"));
for (const page of pages) {
  console.log(`page ${page.number}\n${page.markdown}`);
}
```

Every page comes back with the number a reader sees: PDF pages, page breaks, slides, sheets. The format comes from the bytes, not the file name.

## Options

```ts
const article = await extract(html, {
  baseUrl: "https://news.example/2024/03/rain", // resolves relative links and images
  include: ["article"],                         // convert only these; replaces main-content detection
  exclude: [".newsletter", "aside"],            // leave these out
  cleanedHtml: true,                            // also fill page.html with semantic HTML
  chunkChars: 1500,                             // also split the Markdown into cited chunks
});

const slides = await extract(deck, { pages: { start: 2, end: 4 } });
const table = await extract(bytes, { format: "csv" });
```

| Option | Type | What it does |
|---|---|---|
| `pages` | `{ start, end }` | Converts only this one-based, inclusive page range. |
| `format` | `Format` | Reads the bytes as this format instead of detecting it. CSV and TSV have no magic bytes, so say so when you know. |
| `baseUrl` | `string` | The web page's address, used to resolve relative links and images. |
| `wholePage` | `boolean` | Converts the whole web page instead of only its main content. |
| `include` | `string[]` | CSS selectors for the parts of a web page to convert. |
| `exclude` | `string[]` | CSS selectors for parts of a web page to leave out. |
| `cleanedHtml` | `boolean` | Also writes each web page as cleaned HTML in `page.html`. |
| `chunkChars` | `number` | Also splits the Markdown into `chunks` of at most about this many characters. |

Selectors take element names, `*`, `#id` and `.class`, joined by spaces and `>`.

## Result

`extract` resolves to an `ExtractedDocument`:

- `totalPages`, and `pages`: each with its `number`, `markdown`, `html` when `cleanedHtml` asks for it, and `ocr: "needed"` when it is a scanned page with no text, so you can send just that page to OCR.
- `metadata`: title, description, author, language, published and modified dates, keywords; web pages add site name, canonical URL, preview image, favicon and every `<meta>` tag.
- `links` and `images`: each address in the Markdown once, with its text.
- `outline`: every heading with its level and page.
- `chunks`, when `chunkChars` asks for them: pieces of the Markdown that start at a heading or before the size limit, each with its first and last page and the headings it sits under.

Every type is exported: `ExtractOptions`, `Format`, `ExtractedDocument`, `Page`, `Metadata`, `Link`, `Image`, `Heading` and `Chunk`.

A document that cannot be read, a page range outside the document, an unknown option or format, or an unsupported selector rejects with an `Error` that says why.

## Runtimes

- **Node.js 22.12 or later** and **Bun**: the engine reads its WebAssembly from the package's files. Both `import` and `require` work.
- **Browsers**: the engine fetches its WebAssembly from `new URL("./engine_bg.wasm", import.meta.url)`, which bundlers that follow that pattern, such as Vite, copy as an asset. Pass a `File`, `Blob` or `ArrayBuffer`.

The input is a `Uint8Array` (including a Node.js `Buffer`), an `ArrayBuffer` or a `Blob`. The first call loads the engine; extraction then runs on the calling thread, so in a browser run large documents in a Web Worker to keep the page responsive.

## License

[MIT](https://github.com/stophydotdev/parser/blob/main/LICENSE).

## Build from source

Install the Rust `wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.130 and Node.js 22.18 or later, which runs the TypeScript tests directly. From `bindings/wasm`:

```sh
npm ci
npm run build          # dist/: the engine, its WebAssembly and the TypeScript entry points
npm test               # types with tsc --strict, then node --test
npm run test:bun       # the same tests under Bun
npm run test:browser   # converts a PDF in headless Chromium; pass another browser binary after --
npm pack
```
