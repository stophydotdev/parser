# @astra-pdf/client

A typed HTTP client for the astra-pdf Hono service. Send PDF bytes and receive the total page count and Markdown with original page numbers.

```ts
import { extractPdf } from "@astra-pdf/client";

const document = await extractPdf(await file.arrayBuffer());
```

The client defaults to `http://127.0.0.1:3000/extract`. Pass `endpoint` to use another service address, `pages: { start: 2, end: 4 }` for a one-based inclusive range, or `signal` to cancel the HTTP request.
