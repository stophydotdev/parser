export type ExtractedDocument = {
  totalPages: number;
  pages: { number: number; markdown: string }[];
};

export type ExtractOptions = {
  pages?: { start: number; end: number };
  endpoint?: string | URL;
  signal?: AbortSignal;
};

export async function extractPdf(
  pdf: ArrayBuffer | Blob,
  options: ExtractOptions = {},
): Promise<ExtractedDocument> {
  const url = new URL(options.endpoint ?? "http://127.0.0.1:3000/extract");
  if (options.pages) {
    url.searchParams.set("start", String(options.pages.start));
    url.searchParams.set("end", String(options.pages.end));
  }

  const response = await fetch(url, {
    method: "POST",
    headers: { "content-type": "application/pdf" },
    body: pdf,
    signal: options.signal ?? null,
  });
  if (!response.ok) {
    throw new Error(`PDF extraction failed (${response.status}): ${await response.text()}`);
  }
  return response.json();
}
