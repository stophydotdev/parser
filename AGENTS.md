# parser

Documents into page-cited Markdown for AI tools: PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds and EPUB, in Rust, with thin WebAssembly, Node and Python wrappers.

## Checks

Done means all three pass:

- `cargo fmt --all --check`
- `cargo clippy --all-targets --all-features --locked -- -D warnings`
- `cargo test --locked --all-features`

Warnings are errors. When a lint is wrong for one item, write `#[expect(clippy::name, reason = "...")]` on that item. The reason states the constraint.

## Layout

Each top-level folder is lowercase, one word, and exists only once it holds code.

- `src/` the library. `src/formats/<format>/` reads one format into `src/model.rs` blocks; `src/render.rs` is the only Markdown writer.
- `bindings/` the WebAssembly and Python packages.
- `bench/` benchmarks: quality against public corpora, and speed (`cargo bench`, `throughput.sh`).

## Code

- Every document is untrusted. Bound memory, nesting and decompressed size; return an error, never panic, never hang.
- Output is faithful: never invent, reorder for score, or rewrite the document's text.
- No network, no global state, no environment variables in the library.
- Names carry the meaning. `///` docs on public items are the only comments; a constraint we cannot change goes in the docs of the item it binds.
- Each file stays under 3,000 tokens. Split a growing file into siblings named for each job.
- Tests cover behaviour that matters, next to the code in `#[cfg(test)] mod tests`; whole-format cases go in `tests/`.

## Proof

A quality or speed claim needs a benchmark run: `bench/score.sh` (PDF), `bench/articles.sh` (web pages), `bench/office/run.sh` (office, judged), `cargo bench`. Report before and after from the same machine, and separate measured numbers from estimates.

## Pull requests

- Title: `type(scope): what users get`, lowercase, plain words, e.g. `fix(pdf): table rows stay in reading order`. Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `chore`, `ci`. Scope is the format or folder, or `repo` for root files.
- Body sections: Problem, Change, Scope, Verification (a before/after table or benchmark, or tests by name with counts). End with `Built by <model> (<model id>) in <harness>`. Follow the template.
- Public record: no local paths, machine details, private infrastructure, private repositories, or diaries of attempts.
- One problem per PR, under 3,000 changed lines. `Cargo.lock` and `LICENSE` don't count.
- Squash-merge with the PR title.
