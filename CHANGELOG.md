# Changelog

Changes to the `stophy-parser` crate. The CLI, npm and Python packages follow their own releases.

## 0.4.0

### Added

- `Metadata::alternates` lists a web page's translations from its `<link rel="alternate" hreflang>` tags, each with its language and absolute URL (#85). Code that builds `Metadata` with a struct literal must now set it, which is why this is 0.4.0.

### Fixed

- Main content keeps a landing page's hero. When the best-scoring block sits inside the page's `<main>` element and the page has not marked it as the article body, the whole `<main>` is kept, so its title, tagline, call to action and version come through with the sections below. On rust-lang.org main content now starts with `# Rust` and its tagline instead of `### Performance`. A page that is not an article and whose `<main>` scores highest, such as deno.com, keeps its hero too (#84).
