# Fuzzing

`parser` reads untrusted documents, so no input may panic, abort, hang, or use memory far
beyond its size. These [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets check
that for every format. This directory is its own crate on nightly Rust
([`rust-toolchain.toml`](rust-toolchain.toml)); the main workspace and CI stay on stable.

| Target | Reads |
| --- | --- |
| `pdf` | PDF |
| `docx`, `pptx`, `xlsx` | Word, PowerPoint and Excel packages |
| `odf` | OpenDocument text, spreadsheets and presentations, packaged or flat |
| `rtf` | Rich Text Format |
| `csv` | CSV and TSV |
| `feed` | RSS, Atom and sitemaps |
| `html` | Web pages, including raw HTTP responses with chunked and compressed bodies |
| `detect` | `Format::detect` alone, on any bytes |

Each format target calls `parser::extract` as detected, with the format hint, and with a page
range, the whole web page and a base URL, and checks that returned pages are in order and in
range. The `docx`, `pptx`, `xlsx` and
`odf` targets also take a listing of parts, which they store in a ZIP before extracting, so
mutations reach the XML instead of breaking ZIP checksums:

```
=== [Content_Types].xml
<Types ...>...</Types>
=== word/document.xml
<w:document ...>...</w:document>
```

## Run

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked
cd fuzz
cargo fuzz run -O pdf corpus/pdf seeds/pdf -- \
  -rss_limit_mb=2048 -timeout=10 -max_len=1048576 -max_total_time=600
```

The first directory collects new inputs; the others are read-only seeds. A crash, an input
that takes over 10 seconds, or one that pushes memory past 2 GiB stops the run and is saved
in `artifacts/<target>/`. Add `-fork=4 -ignore_crashes=1 -ignore_timeouts=1 -ignore_ooms=1`
to keep going on four cores and collect every finding. Set `RAYON_NUM_THREADS=1` when
running several jobs at once.

`seeds/` holds a few tiny documents per target. For better coverage, download documents from
public test suites into a new directory and pass its subdirectory as another seed directory:

```sh
./fetch-seeds.sh downloads pdf docx
cargo fuzz run -O pdf corpus/pdf seeds/pdf downloads/pdf -- -rss_limit_mb=2048 -timeout=10 -max_len=1048576
```

Downloads are untrusted documents; nothing in them is run.

## Reproduce a finding

```sh
cargo fuzz run -O pdf artifacts/pdf/crash-<hash> -- -rss_limit_mb=2048 -timeout=10
cargo fuzz tmin -O pdf artifacts/pdf/crash-<hash>
```

`tmin` shrinks the input. Fix the cause, then add the minimized bytes, or a few lines that
build them, to [`../tests/untrusted.rs`](../tests/untrusted.rs). `cargo fuzz coverage <target>
corpus/<target>` measures what a corpus reaches.

Byte-level mutation rarely builds a compressed bomb or a table with one very wide row, so
`tests/untrusted.rs` also holds hand-built documents of that kind.
