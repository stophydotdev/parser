import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import {
  pageCount,
  parse,
  type Chunk,
  type Document,
  type Entry,
  type ParseOptions,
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
<meta name="author" content="Ada Lovelace"><meta property="og:type" content="article"></head><body>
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

test("the package exports pageCount and parse and nothing else", async () => {
  assert.deepEqual(Object.keys(await import("@stophy/parser")).sort(), ["pageCount", "parse"]);
});

test("a PDF converts every page under its number, or only the pages asked for", async () => {
  const document: Document = await parse(pdf);
  assert.equal(document.totalPages, 101);
  assert.equal(document.pages.length, 101);
  const first: Page | undefined = document.pages[0];
  assert.deepEqual(first, { number: 1, markdown: "First page" });

  const range = await parse(pdf, { pages: { start: 2, end: 4 } });
  assert.equal(range.totalPages, 101);
  assert.deepEqual(
    range.pages.map((page) => page.number),
    [2, 3, 4],
  );
});

test("a Blob, an ArrayBuffer and a Uint8Array read the same", async () => {
  const options: ParseOptions = { pages: { start: 1, end: 1 } };
  const bytes = await parse(pdf, options);
  assert.deepEqual(await parse(new Blob([pdf]), options), bytes);
  assert.deepEqual(await parse(await new Blob([pdf]).arrayBuffer(), options), bytes);
});

test("a web page resolves its links and images against baseUrl", async () => {
  const document = await parse(article, { baseUrl: "https://news.example/2024/03/rain" });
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
  assert.equal(document.pages[0]?.rawHtml, undefined);
  assert.equal(document.chunks, undefined);
});

test("onlyMainContent, includeTags and excludeTags choose what of a web page converts", async () => {
  const whole = await parse(article, { baseUrl: "https://news.example/", onlyMainContent: false });
  assert.match(whole.pages[0]?.markdown ?? "", /Most read/);
  assert.ok(whole.links.some((link) => link.url === "https://news.example/weather"));

  const chosen = await parse(article, { includeTags: ["article"], excludeTags: [".newsletter", "h2"] });
  const markdown = chosen.pages[0]?.markdown ?? "";
  assert.match(markdown, /^# Rain in March/);
  assert.doesNotMatch(markdown, /Subscribe|What comes next|Most read|Home/);
});

test("html, rawHtml and chunkChars add the page's HTML, its HTML as sent, and cited chunks", async () => {
  const document = await parse(article, {
    baseUrl: "https://news.example/2024/03/rain",
    formats: ["markdown", "html", "rawHtml"],
    chunkChars: 200,
  });
  const html = document.pages[0]?.html ?? "";
  assert.match(html, /<h2>What comes next<\/h2>/);
  assert.match(html, /<a href="https:\/\/news.example\/2024\/forecast">forecast<\/a>/);
  assert.equal(document.pages[0]?.rawHtml, new TextDecoder().decode(article));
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

test("inputFormat reads bytes as a named format, such as CSV", async () => {
  const inputFormat: Format = "csv";
  const document = await parse(encode("city,rain\nLeeds,31\nYork,27\n"), { inputFormat });
  assert.equal(document.pages[0]?.markdown, "| city | rain |\n| --- | --- |\n| Leeds | 31 |\n| York | 27 |");
});

test("contentType marks bytes as a web page and names their charset", async () => {
  const latin1 = Uint8Array.from("<p>Caf\xe9 cr\xe8me</p>", (char) => char.charCodeAt(0));
  const document = await parse(latin1, { contentType: "text/html; charset=windows-1252" });
  assert.equal(document.pages[0]?.markdown, "Caf\u00e9 cr\u00e8me");
});

test("a web archive converts each successful response under its address", async () => {
  const record = (uri: string, block: string) =>
    `WARC/1.1\r\nWARC-Type: response\r\nWARC-Target-URI: <${uri}>\r\nContent-Type: application/http; msgtype=response\r\nContent-Length: ${encode(block).length}\r\n\r\n${block}\r\n\r\n`;
  const html = (body: string) => `HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n${body}`;
  const warc = encode(
    record("https://docs.example/guide/", html("<article><h1>Guide</h1><p>Read the <a href='ref'>reference</a>.</p></article>")) +
      record("https://docs.example/robots.txt", "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nUser-agent: *"),
  );
  const document = await parse(warc);
  assert.deepEqual(
    document.pages.map((page) => page.markdown),
    [
      "# https://docs.example/guide/\n\n# Guide\n\nRead the [reference](https://docs.example/guide/ref).",
      "# https://docs.example/robots.txt\n\nUser-agent: *",
    ],
  );
});

test("bad options and unreadable documents reject with the reason", async () => {
  await assert.rejects(parse(pdf, { pages: { start: 0, end: 2 } }), /page range must be nonempty/);
  await assert.rejects(parse(pdf, { pages: { start: 3, end: 2 } }), /page range must be nonempty/);
  await assert.rejects(
    parse(pdf, { pages: { start: 200, end: 201 } }),
    /page 200 is outside a document with 101 pages/,
  );
  // @ts-expect-error
  await assert.rejects(parse(pdf, { inputFormat: "doc" }), /unknown variant `doc`/);
  // @ts-expect-error
  await assert.rejects(parse(pdf, { page: 1 }), /unknown field `page`/);
  await assert.rejects(parse(article, { includeTags: ["a:hover"] }), /selector `a:hover` is not supported/);
  // @ts-expect-error
  await assert.rejects(parse(article, { formats: ["screenshot"] }), /unknown variant `screenshot`/);
  await assert.rejects(parse(encode("%PDF-1.7\nnot a pdf")), /PDF is unreadable/);
  const ole = Uint8Array.of(0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1);
  await assert.rejects(parse(ole), /old binary Office file/);
});

test("pageCount counts the pages parse would report", async () => {
  assert.equal(await pageCount(pdf), 101);
  assert.equal(await pageCount(new Blob([pdf])), 101);
  assert.equal(await pageCount(encode("id\n" + "1\n".repeat(1500)), { inputFormat: "csv" }), 2);
  await assert.rejects(pageCount(encode("not a pdf"), { inputFormat: "pdf" }), /PDF is unreadable/);
});

test("feeds and sitemaps list their entries", async () => {
  const sitemap = await parse(
    encode(
      `<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><sitemap><loc>https://news.example/s1.xml</loc><lastmod>2024-03-01</lastmod></sitemap></sitemapindex>`,
    ),
  );
  const entries: Entry[] = [
    { url: "https://news.example/s1.xml", updated: "2024-03-01", isSitemap: true },
  ];
  assert.deepEqual(sitemap.entries, entries);
  assert.equal(sitemap.truncated, false);
  assert.equal((await parse(article)).entries, undefined);
});
