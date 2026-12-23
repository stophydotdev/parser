# The Markdown you get

Every format goes through one writer, so a list or heading looks the same whether it came from a Word file or a web page. The text is the document's own: parser does not summarise, translate or correct it.

| In the document | In the Markdown |
|---|---|
| Heading | `#` to `######` |
| Bold, italic, struck through | `**bold**`, `*italic*`, `~~struck~~` |
| List | `-`, or the number the document shows, nested by indenting |
| Table | A Markdown table. In a PDF, an HTML table |
| Image | `![its alternative text](address)`. The address is empty in an Office file |
| Code on a web page | A fenced block, with its language if the page names it |
| Footnote in Word or OpenDocument | `[^1]`, with the note at the end of that page |
| Equation in Word | LaTeX, between `$` or `$$` |
| Subtitle | `**00:00:01** The words` |
| JSON | A fenced block |

## Tables from a PDF

A PDF table can have merged cells, which a Markdown table cannot show. So parser writes it as HTML, which Markdown allows:

```html
<table>
<tr> <td> Load </td> <td> Rate </td> <td> Cost </td> <td> State </td> </tr>
<tr> <td> 8 </td> <td> 4.5 </td> <td> $12 </td> <td> Ready </td> </tr>
</table>
```

A merged cell has a `colspan` or `rowspan`. If your Markdown viewer shows the tags, turn on its HTML support, and [clean the result](untrusted-files.md#the-markdown-is-untrusted-too) if the file came from a stranger.

In other formats a merged cell keeps its text once, and the cells it covered are empty.

## Headings in a PDF

A PDF does not say what is a heading. parser works it out from the size and weight of the text, so it can miss one, or see one that is not there. Word files, slides and web pages usually name theirs.

## Line breaks

A paragraph of a PDF keeps its line breaks. Markdown shows them as spaces. To search for a phrase, turn them into spaces first:

```python
text = " ".join(page.markdown.split())
```

## One string for the whole document

```python
markdown = "\n\n".join(page.markdown for page in document.pages)
```

```ts
const markdown = document.pages.map((page) => page.markdown).join("\n\n");
```

The command line prints this by itself.

Next: [Chunks for retrieval](chunks.md).
