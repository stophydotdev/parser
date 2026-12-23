# Formats

| Format | Files | One page is |
|---|---|---|
| PDF | `.pdf` | a page |
| HTML | `.html`, `.htm`, `.xhtml`, raw HTTP responses | the document |
| Word | `.docx`, `.docm` | the text up to a page or section break |
| PowerPoint | `.pptx`, `.pptm`, `.ppsx` | a slide with its notes |
| Excel | `.xlsx`, `.xlsm` | a visible sheet |
| OpenDocument | `.odt`, `.ods`, `.odp` | the text up to a page break, a sheet or a slide |
| Rich Text | `.rtf` | the text up to a page break |
| CSV | `.csv`, `.tsv` | 1,000 rows, with the header repeated |
| Feeds | RSS, Atom, sitemaps | the document |
| EPUB | `.epub` | a chapter |
| Text and data | `.txt`, `.md`, `.json`, `.xml`, `.srt`, `.vtt`, `.ipynb` | the document |
| Archives | `.zip`, `.tar`, `.tar.gz`, `.gz`, `.warc` | the pages of each file inside, under its path |
| Saved web pages | `.mht`, `.mhtml` | the document |

## Word pages

A Word file does not store where its pages end: Word works that out when it opens the file. parser splits only at the breaks the author put in. A long report without any is one page, whatever Word shows. OpenDocument text and RTF work the same way. To cite the pages a reader sees, save the document as PDF first.

## Hidden slides and sheets

Both are left out. A hidden slide keeps its number, so slide 3 is page 3 even when slide 2 is hidden. A hidden sheet is not counted.

## CSV

CSV has no signature. parser recognises it when it is clearly a table, and reads it as text when it is not. Name the format to be sure:

```python
parse("export.txt", input_format="csv")
```

```ts
await parse(bytes, { inputFormat: "csv" });
```

```sh
parser --input-format csv export.txt
```

It finds the delimiter itself: a comma, semicolon, tab or pipe.

## Archives

Each file converts in order, and its first page starts with its path as a heading. Page numbers run on across files.

`truncated` is true when a file was left out because it is damaged, protected, of an unknown type, an archive itself, or past the 10,000th.

`pages` and `chunk_chars` apply to the whole archive. The options for web pages do not reach the files in a ZIP or tar archive.

## What is not supported

| File | What to do |
|---|---|
| `.doc`, `.xls`, `.ppt` | Save it as `.docx`, `.xlsx` or `.pptx` |
| A file with a password | Remove the password first |
| Photos, audio, video | Use another tool. parser reads documents |
