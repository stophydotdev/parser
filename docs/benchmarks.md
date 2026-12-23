# Benchmarks

Measured on 23 December 2026, on parser 0.5.0 (commit `40bbca7`).

- **PDF:** first of 13 engines overall, 0.928 against 0.907 for the next.
- **Web pages:** F1 0.976, against 0.970 for the next two.
- **Speed:** half of the PDF pages take under 3 ms, and half of the web pages under 0.35 ms.

## PDF

200 one-page PDFs from [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), scored from 0 to 1 by its own evaluator.

| Engine | Overall | Reading order | Tables | Headings |
|---|---:|---:|---:|---:|
| parser | **0.928** | **0.951** | 0.927 | **0.875** |
| opendataloader hybrid | 0.907 | 0.934 | **0.928** | 0.821 |
| nutrient | 0.885 | 0.925 | 0.708 | 0.819 |
| docling | 0.882 | 0.898 | 0.887 | 0.824 |
| marker | 0.867 | 0.890 | 0.808 | 0.819 |
| unstructured hi_res | 0.841 | 0.904 | 0.588 | 0.749 |
| edgeparse | 0.837 | 0.894 | 0.717 | 0.706 |
| mineru | 0.835 | 0.857 | 0.873 | 0.759 |
| opendataloader | 0.831 | 0.902 | 0.489 | 0.739 |
| pymupdf4llm | 0.735 | 0.885 | 0.401 | 0.424 |
| unstructured | 0.686 | 0.882 | 0.000 | 0.388 |
| markitdown | 0.589 | 0.844 | 0.273 | 0.000 |
| liteparse | 0.576 | 0.866 | 0.000 | 0.000 |

We did not run the other engines. Their Markdown is what the benchmark's repository holds, scored again with the same evaluator. Two more variants of opendataloader hybrid are there, at 0.877 and 0.845.

## Web pages

181 pages of the [article extraction benchmark](https://github.com/scrapinghub/article-extraction-benchmark), scored by its own evaluator with 200 bootstrap samples. These are the ten best of 35 extractors.

| Extractor | F1 | Precision | Recall | Exact |
|---|---:|---:|---:|---:|
| parser | **0.976** ± 0.003 | 0.965 | 0.987 | 0.337 |
| AutoExtract | 0.970 ± 0.006 | **0.984** | 0.956 | **0.470** |
| rs-trafilatura | 0.970 ± 0.004 | 0.951 | **0.990** | 0.287 |
| go-trafilatura | 0.960 ± 0.007 | 0.940 | 0.980 | 0.287 |
| Trafilatura 2.0.0 | 0.958 ± 0.006 | 0.938 | 0.978 | 0.293 |
| Diffbot | 0.951 ± 0.010 | 0.958 | 0.944 | 0.348 |
| newspaper | 0.949 ± 0.008 | 0.964 | 0.934 | 0.326 |
| news-please | 0.948 ± 0.008 | 0.964 | 0.933 | 0.326 |
| go-readability, fork | 0.947 ± 0.005 | 0.914 | 0.982 | 0.166 |
| Readability.js 0.6.0 | 0.947 ± 0.005 | 0.914 | 0.982 | 0.166 |

**Exact** is the share of pages where every word matches, which the benchmark calls accuracy. The other extractors' output comes from the benchmark's repository.

## Speed

Milliseconds for each document, on one machine:

| | Half under | 95% under | Slowest |
|---|---:|---:|---:|
| PDF, one page | 2.95 | 6.15 | 94.6 |
| Web page | 0.33 | 0.67 | 1.48 |

All 200 PDFs, one after another, take 0.65 seconds.

We have not timed the other engines on this machine, so we make no claim about how much faster parser is.

## Where we lose

- **Tables in PDFs:** opendataloader hybrid scores 0.001 more.
- **Precision on web pages:** AutoExtract keeps less that is not the article, and matches the whole text on 47% of pages, against our 34%.
- **Recall on web pages:** rs-trafilatura misses slightly less, 0.990 against 0.987.
- **Scans:** engines with OCR read them. parser only marks them.

## What this does not show

- **Long PDFs.** Every PDF in the set has one page.
- **Office files.** [bench/office](../bench/office/README.md) compares converters on 140 of them, judged by a language model. We have not published a result.
- **Forums, shops and landing pages.** The web pages are news and blog articles.
- **The Python and TypeScript packages' speed.** We timed the Rust library.

## How it was measured

- **Machine:** a cloud server with 4 cores of an Intel Xeon at 2.1 GHz and 16 GB. Scores do not depend on the machine. Times do.
- **PDF times:** one pass over the files, each with the time to join its pages.
- **Web page times:** the median of five passes for each page.
- **Versions:** opendataloader-bench at `7af1d8f`, article-extraction-benchmark at `4a3bc97`.

## Run it yourself

Clone the two benchmarks, and give each script the checkout:

```sh
bench/score.sh ../opendataloader-bench 5
bench/articles.sh ../article-extraction-benchmark 5
```

`score.sh` needs `apted`, `beautifulsoup4`, `lxml` and `rapidfuzz` in the Python it uses. Set `PYTHON` to choose one.
