# Chunks for retrieval

Set a size in characters, and the Markdown also comes back in pieces that say where they are from:

```python
for chunk in parse("handbook.pdf", chunk_chars=1500).chunks:
    print(chunk.first_page, chunk.last_page, chunk.headings)
    print(chunk.text)
```

```ts
const { chunks = [] } = await parse(bytes, { chunkChars: 1500 });
for (const chunk of chunks) {
  console.log(chunk.firstPage, chunk.lastPage, chunk.headings);
  console.log(chunk.text);
}
```

```rust,ignore
let options = ParseOptions { chunk_chars: Some(1500), ..ParseOptions::default() };
for chunk in &parse(&bytes, options)?.chunks {
    println!("{}-{} {:?}", chunk.first_page, chunk.last_page, chunk.headings);
}
```

```sh
parser --json --chunks 1500 handbook.pdf
```

| Field | What it holds |
|---|---|
| `text` | The Markdown of the piece |
| `first_page`, `last_page` | The pages it covers, to cite |
| `headings` | The headings it sits under, outermost first |

## Where a chunk ends

- Each heading starts a new chunk, so short sections make short chunks.
- A paragraph, list or table stays whole if it fits.
- A table split across chunks repeats its header.
- Chunks do not overlap.

The limit counts characters, not tokens. English text has about 4 characters to a token, so 1,500 characters are roughly 375 tokens. Other languages and code have fewer.

## Cite the pages in an answer

Give the model each chunk with its pages, and ask it to name them:

```python
def source(chunk):
    pages = f"{chunk.first_page}" if chunk.first_page == chunk.last_page else f"{chunk.first_page}-{chunk.last_page}"
    return f"[handbook.pdf, p. {pages}] {' > '.join(chunk.headings)}\n{chunk.text}"


chunks = parse("handbook.pdf", chunk_chars=1500).chunks
context = "\n\n".join(source(chunk) for chunk in chunks[:5])
```

Store `first_page`, `last_page` and `headings` next to each embedding, so a search result brings its citation with it. Replace `chunks[:5]` with the ones your search finds.

Next: [Scans and JavaScript pages](scans.md), whose text no chunk has.
