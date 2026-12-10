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

/**
 * A result to return, by the name the Stophy API gives it. Markdown, links and
 * images always come back; `html` and `rawHtml` add to each web page.
 */
export type OutputFormat = "markdown" | "html" | "rawHtml" | "links" | "images";

/** How to parse a document. The names follow the Stophy API's `parse`. */
export type ParseOptions = {
  /** A one-based, inclusive page range. */
  pages?: { start: number; end: number };
  /** Reads the bytes as this format instead of detecting it. */
  inputFormat?: Format;
  /**
   * The `Content-Type` header the bytes came with, such as `text/html; charset=windows-1251`.
   * It marks the bytes as a web page and names their character set.
   */
  contentType?: string;
  /** The web page's address, used to resolve relative links and images. */
  baseUrl?: string;
  /** What to return: `html` fills `page.html` with cleaned HTML, `rawHtml` fills `page.rawHtml`. */
  formats?: OutputFormat[];
  /** Converts only a web page's main content. `true` by default. */
  onlyMainContent?: boolean;
  /**
   * CSS selectors for the parts of a web page to convert. They replace main-content detection.
   * Any selector `querySelectorAll` accepts works, except pseudo-classes that depend on state
   * and `:is()`, `:where()` and `:has()`.
   */
  includeTags?: string[];
  /** CSS selectors for parts of a web page to leave out. */
  excludeTags?: string[];
  /** Also splits the Markdown into `chunks` of at most this many characters. */
  chunkChars?: number;
  /**
   * How web pages write images: `link` (the default) writes `![alt](address)`, `inline` also
   * keeps inline `data:` images, and `omit` leaves images out.
   */
  images?: "link" | "inline" | "omit";
  /** Rejects once the parsed page or the returned text would pass this many bytes. */
  maxOutputBytes?: number;
  /** Attribute values to read from a web page's converted content, by CSS selector. */
  attributes?: { selector: string; attribute: string }[];
};

/** How to count a document's pages. */
export type PageCountOptions = {
  /** Reads the bytes as this format instead of detecting it. */
  inputFormat?: Format;
};

export type Page = {
  number: number;
  markdown: string;
  /** The web page as cleaned HTML, when `formats` has `html`. */
  html?: string;
  /** The web page's HTML as it was sent, when `formats` has `rawHtml`. */
  rawHtml?: string;
  /** Present when the page needs OCR to be read. */
  ocr?: "needed";
  /** Present when a web page is a JavaScript application that needs a browser to show it. */
  render?: "needed";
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

/** An item a feed lists, an address a sitemap lists, or a sitemap a sitemap index lists. */
export type Entry = {
  /** The address as the document writes it: a feed item's link, or a sitemap's `<loc>`. */
  url: string;
  /** A feed item's title as plain text. */
  title?: string;
  /** When the entry last changed, as written: Atom `updated`, RSS `pubDate` or sitemap `lastmod`. */
  updated?: string;
  /** Whether the address is another sitemap, as each entry of a sitemap index is. */
  isSitemap: boolean;
};

export type Chunk = {
  text: string;
  firstPage: number;
  lastPage: number;
  /** The headings the chunk sits under, outermost first. */
  headings: string[];
};

export type Document = {
  totalPages: number;
  pages: Page[];
  metadata: Metadata;
  links: Link[];
  images: Image[];
  outline: Heading[];
  /** Present when `chunkChars` asks for chunks. */
  chunks?: Chunk[];
  /** Values read for `attributes`, one entry per query, in its order. */
  attributes?: { selector: string; attribute: string; values: string[] }[];
  /** The items of a feed, or the addresses of a sitemap or sitemap index, up to 50,000. */
  entries?: Entry[];
  /** Whether a limit left part of the document out. Pages outside `pages` do not count. */
  truncated: boolean;
};
