# Contributing to parser

parser has one maintainer, so review time is the bottleneck. These are the contributions that help most, in order.

## 1. Conversion reports

The most useful thing you can send is a public document that parser converts badly. Open a [conversion report](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml) with:

- a link to the document, or the document itself if you may share it
- the page and what's wrong: missing text, wrong order, a broken table, a heading that isn't one
- what the correct Markdown would be for the part that's wrong

Never attach a private or confidential document.

## 2. Bug fixes

Fix one problem per pull request, and link the issue it closes. Start with a failing test that reproduces it. A small fix of an obvious bug can skip the issue; say why in the PR.

## 3. New formats and features

Open an issue first. Each change has to earn its place on a benchmark: it must move a score or a speed number on a public corpus, not just look closer to the original on one file.

## Pull requests

1. Make your change. [AGENTS.md](AGENTS.md) has the code rules; they apply to people and coding agents alike.
2. Run the checks in [AGENTS.md](AGENTS.md#checks). They must all pass.
3. Title the PR `type(scope): what changed`, in lowercase, and fill in the template, including proof that it works.

If an agent wrote the change, say which model and harness at the end of the PR. That is welcome here.

## Security

Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes, never in a public issue.
