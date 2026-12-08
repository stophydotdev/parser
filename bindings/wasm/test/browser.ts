import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";

const browser = process.argv[2] ?? "chromium";
const dist = new URL("../dist/", import.meta.url);

const page = `<!doctype html><title>parser</title><body><script type="module">
import { extract } from "/dist/index.js";
const pdf = await (await fetch("/sample.pdf")).blob();
const { totalPages, pages } = await extract(pdf, { pages: { start: 1, end: 2 } });
document.body.textContent = JSON.stringify({ totalPages, pages });
</script></body>`;

const files = new Map([
  ["/", { type: "text/html", body: () => Promise.resolve(page) }],
  ["/sample.pdf", { type: "application/pdf", body: () => readFile(new URL("../../../tests/fixtures/sample.pdf", import.meta.url)) }],
  ...["index.js", "extract.js", "engine.js"].map((name) => [
    `/dist/${name}`,
    { type: "text/javascript", body: () => readFile(new URL(name, dist)) },
  ] as const),
  ["/dist/engine_bg.wasm", { type: "application/wasm", body: () => readFile(new URL("engine_bg.wasm", dist)) }],
]);

const server = createServer(async (request, response) => {
  const file = files.get(request.url ?? "");
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": file.type }).end(await file.body());
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const address = server.address();
assert.ok(address !== null && typeof address === "object");

const chrome = spawn(browser, [
  "--headless",
  "--no-sandbox",
  "--disable-gpu",
  "--virtual-time-budget=30000",
  "--dump-dom",
  `http://127.0.0.1:${address.port}/`,
]);
let dom = "";
chrome.stdout.setEncoding("utf8").on("data", (chunk: string) => (dom += chunk));
await once(chrome, "close");
server.close();

const body = /<body>(.*)<\/body>/s.exec(dom)?.[1] ?? dom;
assert.deepEqual(JSON.parse(body), {
  totalPages: 101,
  pages: [
    { number: 1, markdown: "First page" },
    { number: 2, markdown: "Astra document\nSecond line" },
  ],
});
console.log(`${browser} converted the PDF in the page: ${body}`);
