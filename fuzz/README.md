# Fuzzing

One target, `document`, runs every input through format detection, page counting, parsing and decoding.

```sh
cd fuzz
cp -r seeds/document corpus
cargo +nightly fuzz run --target x86_64-unknown-linux-gnu document corpus -- -max_total_time=600 -rss_limit_mb=2048 -timeout=30
```

`seeds/document` holds small documents of every format the test suite builds and the PDF fixtures. A crash is saved under `artifacts/document/`; turn it into a test in `tests/` before fixing it.
