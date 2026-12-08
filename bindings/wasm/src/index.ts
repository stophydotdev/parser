import { extractDocument } from "#engine";

/** A document format, for reading bytes as that format instead of detecting it. */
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
  | "html"
  | "epub"
  | "text"
  | "markdown"
  | "json"
  | "xml"
  | "subtitles"
  | "notebook"
  | "zip"
  | "warc"
  | "mhtml"
  | "tar";

export type ExtractOptions = {
  /** A one-based, inclusive page range. */
  pages?: { start: number; end: number };
  /** Reads the bytes as this format instead of detecting it. */
  format?: Format;
  /** The web page's address, used to resolve relative links and images. */
  baseUrl?: string;
  /** Converts the whole web page instead of only its main content. */
  wholePage?: boolean;
  /** CSS selectors for the parts of a web page to convert. They replace main-content detection. */
  include?: string[];
  /** CSS selectors for parts of a web page to leave out. */
  exclude?: string[];
  /** Also writes each web page as cleaned HTML in `page.html`. */
  cleanedHtml?: boolean;
  /** Also splits the Markdown into `chunks` of at most about this many characters. */
  chunkChars?: number;
};

export type Page = {
  number: number;
  markdown: string;
  /** The page as cleaned HTML, when `cleanedHtml` asks for it. */
  html?: string;
  /** Present when the page needs OCR to be read. */
  ocr?: "needed";
};

export type Metadata = {
  title?: string;
  description?: string;
  language?: string;
  author?: string;
  published?: string;
  modified?: string;
  siteName?: string;
  canonicalUrl?: string;
  image?: string;
  favicon?: string;
  keywords?: string[];
  tags?: { name: string; content: string }[];
};

export type Link = { url: string; text: string };

export type Image = { url: string; alt: string };

export type Heading = {
  /** 1 for `#` through 6 for `######`. */
  level: number;
  text: string;
  page: number;
};

export type Chunk = {
  text: string;
  firstPage: number;
  lastPage: number;
  /** The headings the chunk sits under, outermost first. */
  headings: string[];
};

export type ExtractedDocument = {
  totalPages: number;
  pages: Page[];
  metadata: Metadata;
  links: Link[];
  images: Image[];
  outline: Heading[];
  /** Present when `chunkChars` asks for chunks. */
  chunks?: Chunk[];
};

/** Converts a document of any supported format to Markdown, one page at a time. */
export async function extract(
  input: Uint8Array | ArrayBuffer | Blob,
  options: ExtractOptions = {},
): Promise<ExtractedDocument> {
  const pages = options.pages;
  if (
    pages &&
    (!Number.isInteger(pages.start) ||
      !Number.isInteger(pages.end) ||
      pages.start < 1 ||
      pages.end < pages.start)
  ) {
    throw new RangeError("provide a valid one-based page range");
  }

  const buffer = input instanceof Blob ? await input.arrayBuffer() : input;
  const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  return JSON.parse(extractDocument(bytes, JSON.stringify(options)));
}

/** Converts a PDF, or any other supported document. The same as `extract`. */
export const extractPdf = extract;
