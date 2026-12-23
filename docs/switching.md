# Coming from another converter

One call replaces the other. What comes back is a `Document` with numbered pages, not one string.

| From | Before | After |
|---|---|---|
| MarkItDown | `MarkItDown().convert(path).markdown` | `parse(path)` |
| Docling | `DocumentConverter().convert(path).document.export_to_markdown()` | `parse(path)` |
| PyMuPDF4LLM | `pymupdf4llm.to_markdown(path, page_chunks=True)` | `parse(path).pages` |
| Trafilatura | `trafilatura.extract(html, url=address, output_format="markdown")` | `parse(html, base_url=address)` |

If you need one string, join the pages:

```python
from stophy_parser import parse

markdown = "\n\n".join(page.markdown for page in parse("report.pdf").pages)
```

## What you may notice

- **No OCR.** A scanned page comes back marked, not read. See [Scans](guide/scans.md).
- **No pictures.** An image inside a PDF or Office file is not extracted. Office files keep its alternative text, and web pages keep its address.
- **PDF tables are HTML,** so merged cells survive. See [The Markdown you get](guide/output.md#tables-from-a-pdf).
- **No plugins or models.** Nothing is downloaded on the first run, and the same file gives the same Markdown every time.
- **Bytes decide the format,** not the file name. Name CSV with `input_format="csv"`.
- **No old Office files, audio or photos.** [Formats](guide/formats.md) has the full list.
- **`parse` does not fetch.** Trafilatura has `fetch_url`; here you bring the HTML, as bytes.

## When to stay

- Your documents are mostly scans or photos: use a tool with OCR.
- You need the position of text on the page, or the pictures themselves.
