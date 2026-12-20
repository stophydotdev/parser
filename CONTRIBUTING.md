# Contributing

parser has one maintainer. Reviewing a pull request takes more time than writing one, so most help comes from reports, not code.

## The best way to help

Send a public document that parser converts badly. Open a [conversion report](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml) with the link, the page, what is wrong, and what the right Markdown is. Never attach a private document.

## Rules for a pull request

- Fix one bug per pull request. A small fix of an obvious bug needs no issue. Link the issue for anything larger.
- Open an issue before a new format or feature. It has to move a score or a speed number on a public benchmark.
- Start with a failing test that reproduces the bug.
- Run the checks in [AGENTS.md](AGENTS.md#checks). They must pass.
- Title it `type(scope): what users get`, in lowercase, and fill in the template.
- If an agent wrote the change, name the model and harness on the last line.

A pull request that follows these rules can still be closed.

## Security

Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.
