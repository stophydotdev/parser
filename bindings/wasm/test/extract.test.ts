import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import {
  extract,
  type Chunk,
  type ExtractedDocument,
  type ExtractOptions,
  type Format,
  type Heading,
  type Image,
  type Link,
  type Metadata,
  type Page,
} from "@stophy/parser";

const pdf = await readFile(new URL("../../../tests/fixtures/sample.pdf", import.meta.url));
const encode = (text: string) => new TextEncoder().encode(text);

const article = encode(`<!doctype html><html lang="en"><head><title>Rain in March</title>
<meta name="author" content="Ada Lovelace"></head><body>
<nav><a href="/">Home</a> <a href="/weather">Weather</a></nav>
<main><article><h1>Rain in March</h1>
<p>It rained for three days in a row, the longest spell since records began, and the river rose
past the old mill. Read the <a href="../forecast">forecast</a> for the coming week.</p>
<img src="cloud.png" alt="A grey cloud">
<h2>What comes next</h2>
<p>Forecasters expect drier weather by the weekend, with sun returning to the valley on Sunday.</p>
<div class="newsletter">Subscribe to our newsletter</div>
</article></main>
<aside>Most read: snow in April</aside></body></html>`);

test("the package exports extract and nothing else", async () => {
  assert.deepEqual(Object.keys(await import("@stophy/parser")), ["extract"]);
});

test("a PDF converts every page under its number, or only the pages asked for", async () => {
  const document: ExtractedDocument = await extract(pdf);
  assert.equal(document.totalPages, 101);
  assert.equal(document.pages.length, 101);
  const first: Page | undefined = document.pages[0];
  assert.deepEqual(first, { number: 1, markdown: "First page" });

  const range = await extract(pdf, { pages: { start: 2, end: 4 } });
  assert.equal(range.totalPages, 101);
  assert.deepEqual(
    range.pages.map((page) => page.number),
    [2, 3, 4],
  );
});

test("a Blob, an ArrayBuffer and a Uint8Array read the same", async () => {
  const options: ExtractOptions = { pages: { start: 1, end: 1 } };
  const bytes = await extract(pdf, options);
  assert.deepEqual(await extract(new Blob([pdf]), options), bytes);
  assert.deepEqual(await extract(await new Blob([pdf]).arrayBuffer(), options), bytes);
});

test("a web page resolves its links and images against baseUrl", async () => {
  const document = await extract(article, { baseUrl: "https://news.example/2024/03/rain" });
  const metadata: Metadata = document.metadata;
  assert.equal(metadata.title, "Rain in March");
  assert.equal(metadata.author, "Ada Lovelace");
  assert.equal(metadata.language, "en");
  const links: Link[] = document.links;
  assert.deepEqual(links, [{ url: "https://news.example/2024/forecast", text: "forecast" }]);
  const images: Image[] = document.images;
  assert.deepEqual(images, [{ url: "https://news.example/2024/03/cloud.png", alt: "A grey cloud" }]);
  const outline: Heading[] = document.outline;
  assert.deepEqual(outline, [{ level: 2, text: "What comes next", page: 1 }]);
  assert.equal(document.pages[0]?.html, undefined);
  assert.equal(document.chunks, undefined);
});

test("wholePage, include and exclude choose what of a web page converts", async () => {
  const whole = await extract(article, { baseUrl: "https://news.example/", wholePage: true });
  assert.match(whole.pages[0]?.markdown ?? "", /Most read/);
  assert.ok(whole.links.some((link) => link.url === "https://news.example/weather"));

  const chosen = await extract(article, { include: ["article"], exclude: [".newsletter", "h2"] });
  const markdown = chosen.pages[0]?.markdown ?? "";
  assert.match(markdown, /^# Rain in March/);
  assert.doesNotMatch(markdown, /Subscribe|What comes next|Most read|Home/);
});

test("cleanedHtml and chunkChars add the page's HTML and cited chunks", async () => {
  const document = await extract(article, {
    baseUrl: "https://news.example/2024/03/rain",
    cleanedHtml: true,
    chunkChars: 200,
  });
  const html = document.pages[0]?.html ?? "";
  assert.match(html, /<h2>What comes next<\/h2>/);
  assert.match(html, /<a href="https:\/\/news.example\/2024\/forecast">forecast<\/a>/);
  const chunks: Chunk[] = document.chunks ?? [];
  assert.ok(chunks.length > 1);
  for (const chunk of chunks) {
    assert.equal(chunk.firstPage, 1);
    assert.equal(chunk.lastPage, 1);
  }
  assert.deepEqual(chunks.at(-1), {
    text: "## What comes next\n\nForecasters expect drier weather by the weekend, with sun returning to the valley on Sunday.",
    firstPage: 1,
    lastPage: 1,
    headings: ["What comes next"],
  });
});

test("format reads bytes as a named format, such as CSV", async () => {
  const format: Format = "csv";
  const document = await extract(encode("city,rain\nLeeds,31\nYork,27\n"), { format });
  assert.equal(document.pages[0]?.markdown, "| city | rain |\n| --- | --- |\n| Leeds | 31 |\n| York | 27 |");
});

test("a web archive converts each successful response under its address", async () => {
  const record = (uri: string, block: string) =>
    `WARC/1.1\r\nWARC-Type: response\r\nWARC-Target-URI: <${uri}>\r\nContent-Type: application/http; msgtype=response\r\nContent-Length: ${encode(block).length}\r\n\r\n${block}\r\n\r\n`;
  const html = (body: string) => `HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n${body}`;
  const warc = encode(
    record("https://docs.example/guide/", html("<article><h1>Guide</h1><p>Read the <a href='ref'>reference</a>.</p></article>")) +
      record("https://docs.example/robots.txt", "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nUser-agent: *"),
  );
  const document = await extract(warc);
  assert.deepEqual(
    document.pages.map((page) => page.markdown),
    [
      "# https://docs.example/guide/\n\n# Guide\n\nRead the [reference](https://docs.example/guide/ref).",
      "# https://docs.example/robots.txt\n\nUser-agent: *",
    ],
  );
});

test("bad options and unreadable documents reject with the reason", async () => {
  await assert.rejects(extract(pdf, { pages: { start: 0, end: 2 } }), /page range must be nonempty/);
  await assert.rejects(extract(pdf, { pages: { start: 3, end: 2 } }), /page range must be nonempty/);
  await assert.rejects(
    extract(pdf, { pages: { start: 200, end: 201 } }),
    /page 201 is outside a document with 101 pages/,
  );
  // @ts-expect-error
  await assert.rejects(extract(pdf, { format: "doc" }), /unknown variant `doc`/);
  // @ts-expect-error
  await assert.rejects(extract(pdf, { page: 1 }), /unknown field `page`/);
  await assert.rejects(extract(article, { include: ["a:hover"] }), /selector `a:hover` is not supported/);
  await assert.rejects(extract(encode("%PDF-1.7\nnot a pdf")), /PDF is unreadable/);
});
