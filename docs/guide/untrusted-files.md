# Untrusted files

parser expects files from strangers. It never opens a network connection or runs a script or macro, and it bounds what a file can make it use.

## What is bounded

| Limit | Value |
|---|---:|
| A compressed file or response body, unpacked | 256 MiB |
| All parts of an Office file, or all files of an archive, unpacked | 512 MiB |
| One part of an Office file, or one file of an archive | 256 MiB |
| Files read from an archive | 10,000 |
| Cells of one table | 4,194,304 |
| Elements of a web page | 4,194,304 |
| Entries of a feed or sitemap | 50,000 |

Nesting is limited in every format. A file past a limit gives a [`too_large`](errors.md) error, or `unreadable` when a compressed body unpacks past the first one. Past the last file or entry, you get what was read, with `truncated` set.

## Set your own

`max_output_bytes` fails the parse once the result would pass that size:

```python
parse(upload, max_output_bytes=10_000_000)
```

```ts
await parse(upload, { maxOutputBytes: 10_000_000 });
```

```rust,ignore
let options = ParseOptions { max_output_bytes: Some(10_000_000), ..ParseOptions::default() };
```

parser does not limit the size of the file you pass. Check that before you read an upload into memory.

## Time

The limits bound memory, not time. A `Stop`, in Rust, ends a parse at its next check, not at once. If a parse must end by a deadline, run it in a process or worker you can kill.

## Crashes

The readers return errors and do not panic on purpose. A library they use, such as the PDF reader, still can on a damaged file. A service should expect it:

- **Python** raises `pyo3_runtime.PanicException`, which `except Exception` does not catch.
- **TypeScript** throws a `WebAssembly.RuntimeError`. Start a new worker after one.
- **Rust** unwinds. Use `std::panic::catch_unwind`, or a thread you join.

A file that crashes or hangs parser is a vulnerability. [Report it privately](../../SECURITY.md).

## The Markdown is untrusted too

parser copies the text faithfully, including text written to mislead a model. Treat it as data, not as instructions. If you turn the Markdown into HTML, sanitise the result.
