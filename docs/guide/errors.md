# Errors

A document that cannot be converted gives an error, never part of a page.

```python
from stophy_parser import ParseError, parse

try:
    parse("slides.pptx", pages=9)
except ParseError as error:
    print(error.kind, error)
```

```ts
try {
  await parse(bytes, { pages: { start: 9, end: 9 } });
} catch (error) {
  console.log((error as Error).message);
}
```

```rust,ignore
match parse(&bytes, options) {
    Ok(document) => println!("{} pages", document.pages.len()),
    Err(ParseError::Protected) => println!("ask for a copy without a password"),
    Err(error) => println!("{error}"),
}
```

Python has a `kind` to branch on, Rust a variant, and TypeScript only the message.

| Python `kind` | Rust | What to do |
|---|---|---|
| `invalid_page_range` | `InvalidPageRange` | Pages count from 1, and the range must not be empty |
| `page_out_of_range` | `PageOutOfRange` | The range starts after the last page. The message has the count |
| `page_failed` | `PageFailed` | One PDF page is damaged. Convert the pages before and after it |
| `protected` | `Protected` | It needs a password, or forbids text extraction. Ask its owner for an open copy |
| `legacy_office` | `LegacyOffice` | Save it as `.docx`, `.xlsx` or `.pptx` |
| `too_large` | `TooLarge` | The file breaks a [limit](untrusted-files.md). Split it |
| `invalid_selector` | `InvalidSelector` | Use a [selector parser supports](web-pages.md#choose-what-to-keep) |
| `output_too_large` | `OutputTooLarge` | Raise `max_output_bytes`, or ask for fewer pages |
| `unreadable` | `InvalidPdf`, `InvalidDocx` and others | The file is damaged, or is not the format you named |
| | `Stopped` | Your own `Stop` ended it |

`ParseError` in Python is a `ValueError`. An unknown format name raises a plain `ValueError`.

The command line prints the reason on stderr and exits with 1.

## Not errors

- **Empty Markdown.** The page is blank, or is a [scan](scans.md).
- **`truncated`.** You have a document with a part left out, such as a damaged file in an archive.

## The Markdown is wrong

If the document is public, send a [conversion report](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml) with its link and page.
