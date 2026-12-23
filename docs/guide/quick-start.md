# Quick start

Install the library and convert a document. There is nothing else to download: no models, no system packages.

## Install

| | Command | Needs |
|---|---|---|
| Python | `pip install stophy-parser` | Python 3.9 or later |
| TypeScript | `npm install @stophy/parser` | Node.js 22.12 or later, Bun, or a browser |
| Rust | `cargo add stophy-parser` | Rust 1.100 or later |
| Command line | `cargo install --git https://github.com/stophydotdev/parser --locked parser-cli` | Rust 1.100 or later |

## Convert a document

Python:

```python
from stophy_parser import parse

document = parse("report.pdf")
for page in document.pages:
    print(page.number, page.markdown)
```

TypeScript:

```ts
import { readFile } from "node:fs/promises";
import { parse } from "@stophy/parser";

const document = await parse(await readFile("report.pdf"));
for (const page of document.pages) {
  console.log(page.number, page.markdown);
}
```

Rust:

```rust,no_run
use stophy_parser::{ParseOptions, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("report.pdf")?;
    let document = parse(&bytes, ParseOptions::default())?;
    for page in &document.pages {
        println!("{} {}", page.number, page.markdown);
    }
    Ok(())
}
```

Command line:

```sh
parser report.pdf > report.md
```

`parse` finds the format from the bytes, not from the file name. The same call reads a PDF, a spreadsheet or a web page.

## What comes back

| Field | What it holds |
|---|---|
| `pages` | Each page's `number` and `markdown` |
| `total_pages` | The pages in the whole document, even if you asked for a few |
| `metadata` | The title, author, dates and other fields the document declares |
| `outline` | Every heading, with its level and page |
| `links`, `images` | Each address in the Markdown, once |
| `chunks` | Pieces for retrieval, when you [ask for them](chunks.md) |
| `entries` | The items of a feed or the addresses of a sitemap |
| `truncated` | Whether a limit or an unreadable file left part of the document out |

TypeScript writes the names in camelCase: `totalPages`. In the other pages of this guide, examples start from the `bytes` of a document, and leave out the imports you see here.

Next: [Pages](pages.md).
