import { parseDocument } from "#engine";

export type Format =
  | "pdf"
  | "pptx"
  | "xlsx"
  | "docx"
  | "csv"
  | "tsv"
  | "feed"
  | "rtf"
  | "odt"
  | "ods"
  | "odp"
  | "html";

export type Output = "markdown" | "html" | "text";

export type ParsedPage = {
  number: number;
  content: string;
};

export type ParsedDocument = {
  format: Format;
  output: Output;
  totalPages: number;
  pages: ParsedPage[];
};

export type ParseOptions = {
  pages?: { start: number; end: number };
  /** The web page's address, for resolving relative links and images. */
  baseUrl?: string;
  /** Converts only a web page's main content. Defaults to true. */
  mainContent?: boolean;
};

export async function parse(
  input: Uint8Array | ArrayBuffer | Blob,
  options: ParseOptions = {},
): Promise<ParsedDocument> {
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

  const buffer = input instanceof Blob ? await input.arrayBuffer() : input;
  const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  return JSON.parse(
    parseDocument(
      bytes,
      pages?.start,
      pages?.end,
      options.baseUrl,
      options.mainContent ?? true,
    ),
  );
}
