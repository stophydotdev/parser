# Office benchmark

Quality and speed of the parser on real DOCX, XLSX and PPTX files, against anydoc 0.2.5 (the current leader).
It follows anydoc's published method:

- **Corpus**: 77 public documents (25 DOCX, 27 XLSX, 25 PPTX) from US federal agency sites, pinned by URL and SHA-256 in
  `manifest.tsv`. Federal works are public domain unless a page says otherwise; the files are downloaded, never committed.
- **Ground truth**: LibreOffice renders each document to PDF and `pdftoppm` rasterizes the first six pages at 100 dpi.
- **Quality**: a judge model sees the pages and both tools' Markdown, blind and in both positions, and scores each output
  1 to 5 on completeness, structure, formatting and cleanliness. The score is the mean as a percentage of 5 (anydoc's
  published 88 / 72 / 74 for docx / xlsx / pptx use this scale), averaged over documents. Two position-swapped verdicts that
  disagree count as a tie. A tool with no output on a document gets 1 on every dimension.
- **Speed**: median warm conversion time per document. Both tools are `convert` examples that report their own conversion
  time (no process start, no file read): one cold run, then `ITERS=5` timed runs, median.

The targets are half of anydoc's errors: docx >= 94, xlsx >= 86, pptx >= 87 on the 0-100 scale.

Scores here are head to head (parser against anydoc), while anydoc's published numbers are against other converters, so compare
the two columns of one run and treat the published column as context.

## Run it

```sh
bench/office/run.sh --limit 5 --judge --budget-usd 2     # judge dry run on 5 documents (one per format first)
bench/office/run.sh                                      # all 77 documents: conversion, rendering and speed, no judge calls
```

`run.sh` packs the working tree, runs `shard.sh` on Cloudflare with `cf-job run --egress` (4 vCPU box, up to 8 shards, builds both
tools there, installs LibreOffice there), downloads the results to `~/.cache/office-bench/runs/<job>` and prints
`report.md`. Nothing from the corpus, LibreOffice or anydoc runs on your machine.

| flag | meaning |
|---|---|
| `--limit N` | first N documents, round-robin across formats |
| `--judge` | call the judge. More than 5 documents needs `--budget-usd`, which stops the judge once spent |
| `--pair a,b:c,d` | tools to judge. Default `parser,anydoc`. `anydoc,text` judges anydoc against plain `pdftotext` of the rendered PDF, a floor that always has output |
| `--model M` | judge model, default `claude-sonnet-5-5`. `JUDGE_PRICE_IN` and `JUDGE_PRICE_OUT` set its dollars per million tokens (default 2 and 10) |
| `--shards S` | default one shard per 10 documents, at most 8 |
| `--job`, `--out` | job name and result directory, both new |

A full judged run is two judge calls per document. Use the cost line of the dry-run report to set `--budget-usd` first.

`cf-job clean <job>` removes a job's files from R2 afterwards.

## Parts

| file | job |
|---|---|
| `manifest.tsv` | `id, format, sha256, bytes, url` for every document |
| `corpus.py` | `fetch <new dir> [id ...]` downloads and verifies; `pin <urls file>` adds documents to the manifest |
| `shard.sh` | the Cloudflare job: build, download, render, convert, judge |
| `convert.py` | runs both tools on a shard's documents and times them |
| `judge.py` | the blind pairwise judge through `http://model.internal/v1` |
| `report.py` | per-format scores, speed, win counts and judge cost from the downloaded shards |
| `../../examples/convert.rs` | the parser side: `cargo run --release --example convert -- <file>` |

## Download the corpus yourself

```sh
python3 -I bench/office/corpus.py fetch ~/office-corpus     # a new or empty directory; 108 MB
```

The files are untrusted. Keep them in that directory and pass paths as arguments. `corpus.py` only lists a zip's entries to check the
format and never opens a document.

## Notes

- Until a format is implemented, the parser fails on it. The runner records that as a failure, scores the document 1 on every
  dimension and still judges anydoc's output against the pages, so the table is complete from the first run.
- Pages beyond the sixth are not shown to the judge, which is told to judge only what the pages cover. Each output is cut at 40,000
  characters, as anydoc's harness does.
- Several federal sites refuse non-browser clients, so some documents of the first search are not in the manifest. A document that
  disappears later shows up as a failed download in `fetch`; the manifest is the record, replace the line with `pin`.
- anydoc is built from the crates.io archive, checked against its SHA-256 in `shard.sh`. The archive has no lockfile, so its
  dependencies resolve to the newest compatible versions at run time.
