# Pages

Every page has a number, counting from 1, so an answer can cite the page it came from. [Formats](formats.md) lists what one page is in each format.

## Convert some pages

A range includes both ends:

```python
document = parse("report.pdf", pages=(2, 4))
document = parse("report.pdf", pages=3)
```

```ts
const document = await parse(bytes, { pages: { start: 2, end: 4 } });
```

```rust,ignore
let options = ParseOptions { pages: Some(2..=4), ..ParseOptions::default() };
let document = parse(&bytes, options)?;
```

```sh
parser --pages 2-4 report.pdf
```

Pages keep their own numbers: the first page above is number 2. A range that runs past the last page stops there. A range that starts past it is an [error](errors.md).

The number is the page's position in the file. If a report prints its own numbers, such as `iv` or `A-3`, they can differ.

## Count pages without converting them

```python
from stophy_parser import page_count

page_count("report.pdf")
```

```ts
import { pageCount } from "@stophy/parser";

await pageCount(bytes);
```

```rust,ignore
let pages = stophy_parser::page_count(&bytes, None)?;
```

```sh
parser --page-count report.pdf
```

It gives the same number as `total_pages`. A PDF, a presentation and a workbook are counted without reading a page. Word, OpenDocument, RTF, CSV, EPUB and archives have no count of their own, so they are read to find where their pages break, and only the first page is converted.

## Find a heading's page

`outline` lists every heading of the pages you converted:

```python
for heading in parse("report.pdf").outline:
    print("  " * (heading.level - 1), heading.text, heading.page)
```

```ts
const { outline } = await parse(bytes);
for (const { level, text, page } of outline) console.log("  ".repeat(level - 1), text, page);
```

```rust,ignore
for heading in &document.outline {
    println!("{} {} {}", heading.level, heading.text, heading.page);
}
```

Next: [The Markdown you get](output.md).
