# Security policy

## Reporting a vulnerability

Report privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability**. Please don't open a public issue, and don't attach the document publicly.

We reply within 3 working days and keep you updated until it is fixed. With your permission, we credit you in the release notes.

## What counts

parser reads documents from anywhere, so every input is untrusted. These are vulnerabilities:

- A document that makes parser panic, crash, or abort the process.
- A document that makes it hang, or run far longer than its size justifies.
- A document that makes it allocate memory far beyond its size: ZIP bombs, deep nesting, huge declared dimensions.
- A document that makes parser read or write files, open network connections, or run code.
- Output that leaks data from another document converted in the same process.

A document that converts badly is not a vulnerability. Send that as a [conversion report](https://github.com/stophydotdev/parser/issues/new?template=conversion_report.yml).

## Supported versions

Only the latest release gets fixes. Run the latest version.
