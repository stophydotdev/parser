# Many documents

A parse blocks the thread that calls it. PDF pages, slides and Excel sheets already use every core in Python and Rust, so for one large file there is nothing to do.

## Python

`parse` releases the GIL, so threads convert documents side by side:

```python
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from stophy_parser import ParseError, parse


def convert(path):
    try:
        return path, parse(path)
    except ParseError as error:
        return path, error


with ThreadPoolExecutor() as pool:
    for path, result in pool.map(convert, Path("inbox").glob("*.pdf")):
        print(path, result.total_pages if not isinstance(result, ParseError) else result.kind)
```

## Node.js

`parse` blocks the event loop while it converts. On a server, run it in worker threads: the [TypeScript page](../../bindings/wasm/README.md#keep-a-server-responsive) has a complete pool. In a browser, use a Web Worker.

The WebAssembly package converts on one thread, so a large PDF takes longer than in Python or Rust.

## Rust

Call `parse` from as many threads as you like. PDF pages, slides and sheets run on the current Rayon pool. To choose how many threads one parse uses, call it inside `rayon::ThreadPool::install`.

From async code, hand it to a blocking thread:

```rust,ignore
let document = tokio::task::spawn_blocking(move || parse(&bytes, options)).await??;
```

### Stop at a deadline

Keep a clone of a `Stop`, and call `stop()` on it from any thread:

```rust,no_run
use std::{thread, time::Duration};
use stophy_parser::{ParseError, ParseOptions, Stop, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("report.pdf")?;
    let stop = Stop::new();
    let options = ParseOptions { stop: Some(stop.clone()), ..ParseOptions::default() };
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(10));
        stop.stop();
    });
    match parse(&bytes, options) {
        Err(ParseError::Stopped) => println!("it took too long"),
        result => println!("{} pages", result?.pages.len()),
    }
    Ok(())
}
```

The parse ends at its next check: between pages, between files, and every few hundred rows or paragraphs. For a hard deadline, see [Untrusted files](untrusted-files.md#time).
