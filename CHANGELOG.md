# Changelog

Changes to the `stophy-parser` crate. The CLI, npm and Python packages follow their own releases.

## Unreleased

### Changed

- Cookie notices are left out of web pages, even when nothing else is on the page.
- Blocks of other stories, such as "You may also like", are left out of articles.

### Fixed

- Web pages: code samples keep their comments and captions, introductions before a story are kept, and a card of links over a name no longer removes its paragraph.
- PDF: columns under a grouped header stay apart, a drop cap returns to the word it starts, math letters mapped twice are kept, a bold header over two rows of values reads as a table, and a damaged file returns an error instead of panicking.
- Web pages keep their title and introduction.
- Category, search, documentation and home pages keep their lists of links.
- Product cards on shop pages keep their names and details.
- Review roundups keep the name of the source under each quote.
- Short pages no longer come back with their menus, or empty.
- Web page text under a class such as `authorization` or `author-note` is no longer dropped as an author line.
- PDF: a damaged file can't make later files on the same thread lose pages, and a file of nested font maps can't hang a parse.
- PDF: a file with a damaged object table keeps its first page and its page numbers. It used to repeat the second page in its place, or to return nothing.
- PDF: table rows stay whole where rules part only the header from the rows or box only the amounts, and numbers side by side in one ruled column get a cell each.
- PDF: text on dense tagged pages no longer lands in another row, and fonts whose character list runs over several lines are decoded.
- PDF: Arabic and Hebrew lines, columns and tables read from the right.
- PDF: text at damaged positions can't overflow the stack and end the program.
- PDF: a page that cannot be read is left out and sets `truncated`. It used to fail the whole document.

### Faster

- Tagged PDFs without replacement text no longer load their structure tree. A 492-page document converts in half the time with a fifth of the memory.
- PDF: peak memory no longer grows with threads and pages. A 126-page tagged booklet on 16 threads takes 1/40 of the memory of 0.5.0. PDFs over 2 MB are read by one thread, which is slower than before for some files of several hundred pages.

## 0.5.0

### Breaking changes

- `Document` and `Metadata` are now non-exhaustive. Read fields from the result of `parse` and use `..` when destructuring. External struct literals no longer compile. To build metadata, start with `Metadata::default()` and assign fields.
- `Document::page_references` holds optional whole-page links and images requested with `OutputFormat::PageReferences`. HTML metadata now exposes `canonical_source` and `robots`. Match the non-exhaustive `CanonicalSource` enum with a wildcard arm.

### Fixed

- Long base addresses and pages of tiny tags no longer take unbounded memory (#89).
- Hostile documents stay bounded (#97). A ragged table past 4,194,304 cells is refused with `ParseError::TooLarge` instead of padded (CSV, HTML, EPUB chapters, feed bodies). Link listing scans bracket-heavy lines in linear time with bounded nesting. OpenDocument charges repeated rows and cells against the cell and text budgets before copying them. An archive that leaves a file out (unreadable, unknown type or a nested archive) sets `truncated`, and a file past a safety limit fails the archive.
- Main content keeps article examples (tables, code and figures inside an article's asides) and section headings, while boilerplate asides, callouts with forms and negative-class sections are still removed (#98).
- Pages that need a browser are flagged from their visible text before filtering, when they run scripts and carry an app shell (a mount root, a hashed bundle, or a JavaScript-required notice) (#98).

### Added

- `OutputFormat::PageReferences` returns the whole page's links, each with its anchor text and `rel`, and its images, from the same parse as the main content, within the output budget (#98).

## 0.4.0

### Added

- `Metadata::alternates` lists a web page's translations from its `<link rel="alternate" hreflang>` tags, each with its language and absolute URL (#85). Code that builds `Metadata` with a struct literal must now set it, which is why this is 0.4.0.

### Fixed

- Main content keeps a landing page's hero. When the best-scoring block sits inside the page's `<main>` element and the page has not marked it as the article body, the whole `<main>` is kept, so its title, tagline, call to action and version come through with the sections below. On rust-lang.org main content now starts with `# Rust` and its tagline instead of `### Performance`. A page that is not an article and whose `<main>` scores highest, such as deno.com, keeps its hero too (#84).
