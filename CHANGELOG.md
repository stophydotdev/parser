# Changelog

The Rust crate, the npm package and the Python package share these versions.

## Unreleased

### New

- Rust: `Metadata` has a new field, `feeds`, with the address of each RSS and Atom feed the page names.

### Fixed

- Web pages keep author names, dates and tags beside their text.
- Forum threads and front pages keep who posted, when, and the points and comment counts.
- Lists of stories keep their comment counts.
- A home page keeps its title when that title links to itself.

## v0.5.1

### Faster and lighter

- Long PDFs use far less memory: a 126-page booklet takes 58 MB on 16 threads, down from 2.1 GB.

### Changed

- PDFs of several hundred pages can take longer than in v0.5.0: 492 pages take 0.91 s, up from 0.72 s on 4 threads.
- A PDF page that cannot be read is left out and the result is marked truncated. The other pages keep their numbers.
- Blocks of other stories, such as You may also like, are left out of articles.

### Fixed

- Table rows in PDFs stay together and in order in many more files.
- Numbers on most dense PDF pages no longer land in another row.
- PDF fonts with long character lists give the right letters.
- Arabic and Hebrew PDFs read from the right, except lines with vowel signs.
- Damaged PDFs return an error or their readable pages instead of crashing.
- Web pages keep their title, introduction and lists.
- Shop product cards keep their names and details.
- Web pages keep text whose class only looks like an author line, such as authorization.
- Code samples on web pages keep their comments and captions.
- Most cookie notices are left out.

### Security

- A PDF with nested font maps can no longer hang a parse.
- A damaged PDF can no longer crash the program.

## v0.5.0

### New

- One parse can return every link and image of a web page next to its main content, with each link's text and rel value.
- Web page metadata says where the canonical address came from and what the page allows search robots to do.

### Changed

- An archive that leaves a file out is marked truncated.
- An archive with a file past a safety limit returns an error instead of leaving that file out.
- A table that would pass 4,194,304 cells once its short rows are filled returns a "too large" error.

### May break your code

- Rust: `Document` and `Metadata` can gain fields, so code that builds them field by field no longer compiles. Start from `Metadata::default()` and set fields.
- Rust: taking `Document` or `Metadata` apart in a pattern needs `..` at the end.
- Rust: a match on `CanonicalSource` needs a wildcard arm.

### Fixed

- Articles keep the tables, code and figures in their side notes, and their section headings.
- Short pages that need a browser to show their text are marked as such.

### Security

- A web page with a very long base address, or with millions of tiny tags, no longer takes unbounded memory.
- A small CSV file or web page with very uneven table rows can no longer grow into a huge result.
- A line full of brackets no longer slows down the search for links.
- An OpenDocument file that repeats rows or cells many times is stopped before they are copied.

## v0.4.0

Released for the Rust crate only. The npm and Python packages got these changes in v0.5.0.

### New

- Web page metadata lists the page's translations, each with its language and address.

### May break your code

- Rust: `Metadata` has a new field, `alternates`. Code that builds it field by field must set it.

### Fixed

- Landing pages keep their title, tagline, main links and version instead of only their best-scoring section.
- Pages that are not articles keep the introduction in their main element.

## v0.3.1

### New

- A new function lists every image address on a web page, in Rust and Python.

### Fixed

- Web pages keep their data tables.
- Web pages keep their section headings, as on Wikipedia.
- Reference pages keep whole sections that were dropped before.
- Listing pages, such as product grids, keep all their items.

## v0.3.0

### New

- Choose parts of a web page with any CSS selector.
- Pages that need a browser to show their text are marked.
- Choose whether images are linked, kept inline or left out.
- Read chosen attributes from web page elements.
- Set a limit on the size of the output.
- Stop a parse partway from Rust.
- Count a document's pages without converting it.
- Feeds and sitemaps return a list of their entries.
- Rust can decode a compressed response body, with a size limit.

### Changed

- A page range that ends past the last page reads up to the last page instead of returning an error.
- Web page images use the widest version the page offers.
- A web page without readable text converts from its structured data, when it has some.
- Scanned PDF pages that hold only a header or page number as text are marked for OCR.

### May break your code

- Rust: `ParseOptions` has new fields. Code that builds it without `..ParseOptions::default()` must set them.
- Rust: `Document` and `Page` have new fields. Code that builds them, or takes them apart without `..`, must add them.

## v0.2.0

### New

- Pass the content type header of a response, so that a page's character set is read correctly.

### Faster and lighter

- Workbooks with many sheets convert up to 2.6 times faster.
- Large OpenDocument files convert about 12% faster.
- PDF and Office files convert 7 to 8% faster.

### Changed

- Old Word, Excel and PowerPoint files, and files locked with a password, each return their own clear error.

### May break your code

- Rust: `ParseOptions` has a new field, `content_type`. Code that builds it without `..ParseOptions::default()` must set it.

### Fixed

- Forum threads keep every post, in order.
- Product pages keep their details.

## v0.1.0

### New

- First release, for Rust, JavaScript and Python.
- Converts documents to Markdown and keeps each page's number.
- Reads PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB, text, JSON, XML, subtitles and notebooks.
- Reads ZIP and tar archives, web archives and saved web pages.
- Returns metadata, links, images and an outline of headings.
- Splits a document into chunks of a chosen size, each with its pages and headings.
- Marks scanned PDF pages that need OCR.
