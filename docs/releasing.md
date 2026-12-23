# Releasing

For maintainers. Each package has its own version and its own tag. Raise the version in a pull request, merge it, then push the tag from `main`.

| Package | Version | Tag | Published to |
|---|---|---|---|
| Rust | `Cargo.toml` | `crate-v<version>` | crates.io |
| TypeScript | `bindings/wasm/package.json` and `package-lock.json` | `npm-v<version>` | npm |
| Python | `bindings/python/Cargo.toml` | `python-v<version>` | PyPI |

1. Run the [checks](../AGENTS.md#checks).
2. Raise the version, and update `Cargo.lock`. For the crate, add a section to [CHANGELOG.md](../CHANGELOG.md).
3. If the scores moved, run the [benchmarks](benchmarks.md#run-it-yourself) and update that page, the chart in `assets/`, and the pages that quote it: the README and the Python, TypeScript and crate pages.
4. If you changed a guide page, run `python3 .github/llms.py`.
5. Merge, then push the tag:

```sh
git tag crate-v0.5.0
git push origin crate-v0.5.0
```

Each workflow refuses a tag that does not match the version. The crate and npm workflows run their tests before they publish. The Python workflow only builds the wheels, so check that `bindings-python` passed on `main` first.

crates.io and PyPI use trusted publishing, so no token is stored for them. npm uses the `NPM_TOKEN` secret.

Starting a release workflow by hand, from Actions, does everything except publish.
