# Benchmarks

Each benchmark below has its harness in this folder, so you can rerun it.

## PDF

200 real-world PDFs from [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), scored from 0 to 1 by the benchmark's evaluator. parser and pdf-inspector ran on our machine. The other scores come from predictions each engine's maintainers committed to the benchmark, rescored with the same evaluator version.

```bash
bench/score.sh <opendataloader-bench checkout>
```

| Engine | Overall | Reading order | Tables | Headings |
|---|---:|---:|---:|---:|
| parser | 0.928 | 0.951 | 0.927 | 0.875 |
| opendataloader hybrid | 0.907 | 0.934 | 0.928 | 0.821 |
| nutrient | 0.885 | 0.925 | 0.708 | 0.819 |
| docling | 0.882 | 0.898 | 0.887 | 0.824 |
| pdf-inspector | 0.870 | 0.911 | 0.800 | 0.777 |
| marker | 0.867 | 0.890 | 0.808 | 0.819 |
| mineru | 0.835 | 0.857 | 0.873 | 0.759 |
| opendataloader | 0.831 | 0.902 | 0.489 | 0.739 |
| pymupdf4llm | 0.735 | 0.885 | 0.401 | 0.424 |
| markitdown | 0.589 | 0.844 | 0.273 | 0.000 |

Speed on the same 200 files, with both libraries in one Rust process on a 4-vCPU AMD EPYC cloud machine:

| | parser | pdf-inspector |
|---|---:|---:|
| Whole corpus | 0.65 s | 1.65 s |
| Median per file | 2.7 ms | 4.4 ms |
| 95th percentile per file | 6.3 ms | 25 ms |
| Slowest file | 84 ms | 290 ms |
| Files with no output | 0 | 2 |

## HTML main content

The 181 pages of the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark), scored by its evaluator against every extractor in its published table. parser takes 2.4 million CPU instructions on the median page, on one thread.

```bash
bench/articles.sh <article-extraction-benchmark checkout>
```

| Extractor | F1 | Precision | Recall |
|---|---:|---:|---:|
| parser | 0.980 | 0.972 | 0.987 |
| rs-trafilatura | 0.970 | 0.951 | 0.990 |
| Zyte AutoExtract | 0.970 | 0.984 | 0.956 |
| Trafilatura 2.0 | 0.958 | 0.938 | 0.978 |
| Readability.js | 0.947 | 0.914 | 0.982 |

## Word, Excel and PowerPoint

77 public US-government documents. A language model compared each tool's Markdown with the document's first six pages rendered by LibreOffice. It did not know which tool wrote which output, saw each pair twice with the order swapped, and scored completeness, structure, formatting and cleanliness from 0 to 100. Both tools ran on the same 4-vCPU cloud machine.

| Format | parser | anydoc | parser median time | anydoc median time |
|---|---:|---:|---:|---:|
| Word | 79.1 | 76.1 | 4.0 ms | 16.0 ms |
| Excel | 72.3 | 65.8 | 13.2 ms | 55.0 ms |
| PowerPoint | 62.8 | 69.1 | 2.6 ms | 16.5 ms |

These scores predate three office fixes. PowerPoint now keeps text from slide layouts and masters, Excel shows HTML typed into cells as text, and Word keeps distinct section headers and footers. No judged run has scored them yet. [office](office) holds the harness, the corpus manifest and the judge prompt, and ranks parser against anydoc, docling, markitdown, unstructured, kreuzberg, mammoth, pandoc and LibreOffice on seven formats.

## Rich Text, CSV and feeds

| Format | Result |
|---|---|
| Rich Text | All 722 public files convert, from Word, LibreOffice, TextEdit and WordPad, including Cyrillic and Japanese. The median file takes 0.2 ms and the 95th percentile 2.5 ms. 2,166 corrupted copies convert or return an error, with no crashes. |
| CSV | 67 to 150 MB per second on one thread, on public datasets of 53 to 74 MB |
| RSS, Atom and sitemaps | 0.35 to 0.8 ms for typical government agency feeds |

These three ran on a busy 8-core machine, so the times are slower than on an idle one.
