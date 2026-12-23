# parser

Documents to page-numbered Markdown. A Rust library with WebAssembly, Node and Python packages.

## Checks

All three must pass. Warnings are errors.

- `cargo fmt --all --check`
- `cargo clippy --all-targets --all-features --locked -- -D warnings`
- `cargo test --locked --all-features`

When a lint is wrong for one item, write `#[expect(clippy::name, reason = "...")]` on that item and state the constraint in the reason.

## Layout

- `src/` is the library. `src/formats/<format>/` reads one format into `src/model.rs` blocks. `src/render.rs` is the only Markdown writer.
- `bindings/` holds the WebAssembly and Python packages.
- `cli/` is the command-line tool.
- `docs/` is the guide. Run `python3 .github/llms.py` after you change it, `llms.txt` or a package's README, then `python3 .github/links.py`.
- `bench/` measures quality and speed. `fuzz/` fuzzes every reader.

## Code

- Every document is untrusted. Bound memory, nesting and decompressed size. Return an error. Never panic or hang.
- Output is faithful. Never invent, reorder or rewrite the document's text.
- No network, global state or environment variables in the library.
- `///` docs on public items are the only comments.
- Keep each file under 3,000 tokens.
- Unit tests sit next to the code. Whole-format cases go in `tests/`.

## Proof

A quality or speed claim needs a before and after run on the same machine: `bench/score.sh` for PDF, `bench/articles.sh` for web pages, `cargo bench` for speed.

## Pull requests

- Title: `type(scope): what users get`, lowercase. Types are `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `chore` and `ci`.
- Body: follow `.github/pull_request_template.md`. Keep it short.
- One problem per pull request, under 3,000 changed lines without lockfiles.
- No local paths, machine details or private infrastructure. This is a public record.
- Squash-merge with the title.
