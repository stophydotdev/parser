# Office benchmark

Quality and speed of the parser against other converters on real DOCX, XLSX, PPTX, ODT, ODS, ODP and RTF files. One command
produces a per-format table of judge scores, win counts and conversion speed for every tool.

- **Corpus**: public government and EU documents, pinned by URL and SHA-256 in `manifest.tsv` (`corpus.py` downloads and
  verifies them; they are never committed). See [Corpus](#corpus) for the sources and why they may be redistributed.
- **Ground truth**: LibreOffice renders each document to PDF and `pdftoppm` rasterizes the first six pages at 100 dpi.
- **Quality**: a judge model sees the pages and two tools' Markdown, blind and in both positions, and scores each output 1 to
  5 on completeness, structure, formatting and cleanliness. The score is the mean as a percentage of 5, averaged over
  documents. Two position-swapped verdicts that disagree count as a tie. A tool with no output on a document gets 1 on every
  dimension. Every tool is judged against the parser (parser against that tool), so a tool's score is its pair's score, and
  the parser's own score is its mean over all its pairs.
- **Speed**: median warm conversion time per document: one cold run, then `ITERS=5` timed runs. How it is timed depends on the
  tool, and the report says which (`speed timed`):
  - `in-process`: the parser and anydoc are `convert` examples that report their own conversion time; the Python libraries
    run in a worker that imports the library and builds its converter once, then times each call. No interpreter or process
    start, no file read into the timer.
  - `process spawn`: pandoc and LibreOffice are command-line tools, timed around the whole process, spawn included.

## Tools

Versions are pinned in `tools.json` and installed by `install.sh` (every release at least two weeks old when it was pinned;
the Python libraries are resolved by `uv --exclude-newer 2026-11-24`, so their dependencies are too). A tool only runs on the
formats it supports; the report shows `-` for the rest, and a failure on a supported format scores 1 on every dimension.

| tool | version | formats | how it is run |
|---|---|---|---|
| parser | this checkout | all seven | `examples/convert.rs` |
| anydoc | 0.2.5 | all seven | its `convert` example, built from the crates.io archive |
| docling | 2.152.0 | all seven | `DocumentConverter().convert(path).document.export_to_markdown()`; it reads RTF by converting to DOCX with LibreOffice, so its RTF time includes a `soffice` run |
| markitdown | 0.1.9 | docx xlsx pptx | `MarkItDown().convert(path).markdown` |
| unstructured | 0.27.37 | docx xlsx pptx odt rtf | `partition(filename=...)` (default `auto` strategy), then `elements_to_md`; odt and rtf go through pandoc |
| kreuzberg | 4.10.4 | docx xlsx pptx odt ods rtf | `extract_file_sync` with `output_format="markdown"` |
| mammoth | 1.13.0 | docx | `convert_to_markdown` |
| pandoc | 3.14 | docx xlsx pptx odt rtf | `pandoc --sandbox -t gfm --wrap=none` |
| libreoffice | 26.8.3 | docx odt rtf | `soffice --headless --convert-to md`: LibreOffice's own Markdown export, which exists for Writer documents only |

The format lists are what each tool accepted in a trial on one document of every format: markitdown has no ODF reader and,
for RTF, returns the file's source text; kreuzberg rejects ODP; unstructured does not recognize ODS or ODP; pandoc has no ODS or
ODP reader; LibreOffice reports `no export filter` for spreadsheets and presentations.

`text` (plain `pdftotext` of the rendered PDF) is an optional floor that always has output: `--tools text`.

## Run it

You need Docker. Judging also needs [Claude Code](https://claude.com/claude-code) (`claude`) installed and logged in on the
machine that runs `run.sh`.

```sh
bench/office/run.sh --out ~/office-run --limit 6 --tools anydoc,docling,pandoc,libreoffice --judge   # judge dry run: 6 documents
bench/office/run.sh --out ~/office-run-full                                     # all documents, every tool: conversion and speed, no judge
bench/office/judge.py ~/office-run-full --max-calls 400 --max-minutes 240        # judge a finished run, a part at a time
```

`run.sh` builds `Dockerfile` (the image pins the base image, LibreOffice, Rust, pandoc, anydoc and the Python libraries and
builds the parser example), starts one container per shard, then judges (with `--judge`) and prints `report.md` from the
results directory. The documents are downloaded inside the container, which is started without capabilities. Nothing from
the corpus runs on the host. A container writes the Markdown of every tool and the rendered pages into the results directory
(`out/`, `truth/`), so judging is a separate step that needs nothing but those files.

| flag | meaning |
|---|---|
| `--out DIR` | results directory, new or empty, required |
| `--limit N` | first N documents, round-robin across formats |
| `--tools a,b` | competitors to convert, time and judge (default all); the parser always runs |
| `--shards S` | containers side by side, default 1. Shards share the CPUs, so keep 1 for the speed table |
| `--judge` | run the judge after the conversion. More than 6 documents needs `--max-calls` |
| `--max-calls N` | the most judge calls to make |
| `--max-minutes M` | also start no judge call after M minutes |
| `--workers W` | judge calls in parallel, default 4 |
| `--model M` | judge model, default `claude-opus-5-5` |

A judged run is two judge calls per document per tool that supports its format. Run the 6-document dry run first: the `Judge
usage` section of its report gives the time per call, how many verdicts parsed, and the projected time of the full run.
`judge.py` skips calls it already made, so a judged run can be continued with the same command.

## The judge

Each call is one headless Claude Code run, `claude -p ... --output-format json`, so it needs no API key and runs on the
logged-in account (calls count against that account's usage limits). The runner starts it from a temporary folder that
holds only that document's page images and the two outputs, renamed `a.md` and `b.md`, and the prompt names their absolute
paths and asks for the JSON verdict. Flags and why:

- `--tools Read --allowedTools Read`: the session can open the files and nothing else: no shell, no writes, no web.
- `--setting-sources ""`, `--disable-slash-commands`, `--strict-mcp-config`: no user or project settings, skills or MCP servers.
- `--no-session-persistence`: nothing is saved to disk.
- No permission-bypass flag: a read outside the temporary folder would need a permission that a headless run cannot give.
- `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `ANTHROPIC_BASE_URL` are removed from the child's environment, so an API key
  in the caller's environment is never used.

A verdict that is missing or malformed after one retry is a judge failure for that pair and position: it goes to
`judge-failures.jsonl`, the report counts it, and the pair is left out of the score. Claude Code's `--bare` mode would also skip
instruction-file discovery, but it only authenticates with an API key, so it is not used; the temporary folder keeps project
instruction files out, and the prompt tells the session to read nothing but the named files.

## Parts

| file | job |
|---|---|
| `tools.json` | every tool: version, pin, how it is timed, the formats it runs on; the formats of the corpus |
| `manifest.tsv` | `id, format, sha256, bytes, url` for every document |
| `Dockerfile`, `install.sh`, `pin.sh` | the pinned image and the script that installs the tools into it |
| `run.sh` | the runner: plans the documents, builds the image, starts the shards, prints the report |
| `shard.sh` | what a container does: download, render, convert and time |
| `corpus.py` | `fetch <new dir> [id ...]` downloads and verifies; `pin <urls file>` adds documents to the manifest |
| `convert.py` | runs the tools on a shard's documents and times them |
| `judge.py` | the blind pairwise judge, through Claude Code; runs on the host |
| `report.py` | tools, speed, per-format scores and win counts, and judge usage from the results |
| `../../examples/convert.rs` | the parser side: `cargo run --release --example convert -- <file>` |

## Corpus

```sh
python3 -I bench/office/corpus.py fetch ~/office-corpus     # a new or empty directory
```

The files are untrusted. Keep them in that directory and pass paths as arguments. `corpus.py` only lists a zip's entries (and
reads an OpenDocument file's `mimetype` entry, or the first bytes of an RTF file) to check the format, and never opens a
document.

The 25 DOCX, 27 XLSX and 25 PPTX files come from US federal agency sites. The 18 ODT, 13 ODS, 10 ODP and 22 RTF
files (140 documents in all) come from sources whose documents are public domain or published for reuse:

| format | files | source | basis |
|---|---|---|---|
| odt | 18 | `assets.publishing.service.gov.uk` (UK central government) | Open Government Licence v3.0 |
| ods | 11, 2 | the same host; European Commission knowledge portals (`knowledge4policy`, `knowledge-for-policy`) | Open Government Licence v3.0; Commission reuse policy (CC BY 4.0) |
| odp | 3, 5, 1, 1 | NIH (`afni.nimh.nih.gov`); `europa.eu` kids corner; `interoperable-europe.ec.europa.eu`; `copyright.gov` | US federal work; Commission reuse policy (CC BY 4.0); US federal work |
| rtf | 13, 9 | US federal sites (USDA, EPA, HUD, CDC, NASA, NLM); the UK host above | US federal work; Open Government Licence v3.0 |

Sites that refuse non-browser clients are not in the manifest. A third-party item inside a document keeps its own terms.

## Notes

- Pages beyond the sixth are not shown to the judge, which is told to judge only what the pages cover. Each output is cut at 40,000
  characters.
- Every tool runs with its default options. Some (mammoth, LibreOffice, docling on some documents) write images into the
  Markdown as base64 `data:` URIs by default; that text counts toward the 40,000 characters and the judge sees it.
- A document that disappears later shows up as a failed download in `fetch`; the manifest is the record, replace the line with `pin`.
- anydoc and the Python libraries are built from their release archives; the anydoc crate has no lockfile, so its dependencies
  resolve to the newest compatible versions when the image is built.
