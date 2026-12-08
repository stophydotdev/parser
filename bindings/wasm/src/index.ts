import { extractDocument } from "#engine";

export type ExtractedDocument = {
  totalPages: number;
  pages: { number: number; markdown: string }[];
};

export type ExtractOptions = {
  pages?: { start: number; end: number };
};

export async function extractPdf(
  pdf: Uint8Array | ArrayBuffer | Blob,
  options: ExtractOptions = {},
): Promise<ExtractedDocument> {
  const pages = options.pages;
  if (
    pages &&
    (!Number.isInteger(pages.start) ||
      !Number.isInteger(pages.end) ||
      pages.start < 1 ||
      pages.end < pages.start ||
      pages.end > 0xff_ff_ff_ff)
  ) {
    throw new RangeError("provide a valid one-based page range");
  }

  const input = pdf instanceof Blob ? await pdf.arrayBuffer() : pdf;
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  return JSON.parse(extractDocument(bytes, pages?.start, pages?.end));
}
