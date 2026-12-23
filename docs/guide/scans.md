# Scans and JavaScript pages

parser reads the text a document holds. Some pages hold none, and it tells you which, so you send only those to a slower tool.

## Scanned PDF pages

A page that is only a picture of text has `ocr` set:

```python
from stophy_parser import Ocr, parse

scanned = [page.number for page in parse("scan.pdf").pages if page.ocr == Ocr.NEEDED]
```

```ts
const { pages } = await parse(bytes);
const scanned = pages.filter((page) => page.ocr === "needed").map((page) => page.number);
```

```rust,ignore
let scanned = document.pages.iter().filter(|page| page.ocr == Ocr::Needed);
```

```sh
parser --json scan.pdf | jq -r '.pages[] | select(.ocr == "needed") | .number'
```

Its Markdown is empty, or holds only a header, footer or page number printed on the scan. parser has no OCR of its own.

Only PDF pages are checked. An image inside a Word file or a slide is not.

## Web pages that need a browser

A page that builds its content with JavaScript has `render` set:

```python
from stophy_parser import Render, parse

if parse(html).pages[0].render == Render.NEEDED:
    print("open it in a browser, then parse the HTML the browser has")
```

```ts
const [page] = (await parse(html)).pages;
if (page.render === "needed") console.log("open it in a browser first");
```

```rust,ignore
if document.pages[0].render == Render::Needed {
    println!("open it in a browser first");
}
```

[stophwright](https://github.com/stophydotdev/stophwright) is our browser library for that step.

`render` is a guess from the HTML: scripts, and little or no readable text. A page that shows some text and loads the rest later is not flagged.
