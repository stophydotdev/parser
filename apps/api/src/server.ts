import { fileURLToPath } from "node:url";
import { Hono } from "hono";

const binary =
  Bun.env.ASTRA_PDF_BIN ??
  fileURLToPath(new URL("../../../target/release/astra-pdf-cli", import.meta.url));
const app = new Hono();

app.post("/extract", async (c) => {
  const { start, end } = c.req.query();
  let pages: string[] = [];
  if (start !== undefined || end !== undefined) {
    if (
      start === undefined ||
      end === undefined ||
      !/^[1-9]\d*$/.test(start) ||
      !/^[1-9]\d*$/.test(end) ||
      !Number.isSafeInteger(Number(start)) ||
      !Number.isSafeInteger(Number(end)) ||
      Number(start) > Number(end)
    ) {
      return c.text("provide an inclusive page range using start and end", 400);
    }
    pages = [start, end];
  }

  const worker = Bun.spawn([binary, ...pages], {
    stdin: await c.req.blob(),
    stdout: "pipe",
    stderr: "pipe",
  });
  const [code, output, error] = await Promise.all([
    worker.exited,
    new Response(worker.stdout).text(),
    new Response(worker.stderr).text(),
  ]);
  if (code === 2) {
    return c.text(error.trim(), 422);
  }
  if (code !== 0) {
    return c.text("PDF extraction worker failed", 500);
  }
  return c.body(output, 200, { "content-type": "application/json" });
});

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: Number(Bun.env.PORT ?? 3000),
  fetch: app.fetch,
});

console.log(`Listening on ${server.url}`);
