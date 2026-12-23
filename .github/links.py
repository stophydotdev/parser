"""Checks that every link from a page of the docs to this repository leads to a file and heading."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OWN = re.compile(
    r"https://(?:github\.com/stophydotdev/parser/blob|raw\.githubusercontent\.com/stophydotdev/parser)/main/"
)
CODE = re.compile(r"```.*?```|`[^`\n]*`", re.DOTALL)
LINK = re.compile(r"\]\(([^)\s]+)\)|(?:src|srcset|href)=\"([^\"]+)\"")
PUBLISHED = ("bindings/python/README.md", "bindings/wasm/README.md", "docs/crate.md", "llms.txt")


def anchors(path: Path) -> set[str]:
    """List the anchors GitHub gives a page's headings."""
    text = re.sub(r"```.*?```", "", path.read_text(encoding="utf-8"), flags=re.DOTALL)
    headings = re.findall(r"^#+ (.+)$", text, re.MULTILINE)
    return {re.sub(r"[^\w\- ]", "", heading.lower()).replace(" ", "-") for heading in headings}


def problems(page: Path) -> list[str]:
    """Describe the broken links of one page."""
    name = page.relative_to(ROOT).as_posix()
    found = []
    for match in LINK.finditer(CODE.sub("", page.read_text(encoding="utf-8"))):
        link = match[1] or match[2]
        own = OWN.match(link)
        if not own and re.match(r"https?://|mailto:", link):
            continue
        if not own and not link.startswith("#") and name in PUBLISHED:
            found.append(f"{name}: relative link on a published page: {link}")
            continue
        path, _, anchor = (link[own.end() :] if own else link).partition("#")
        target = (ROOT if own else page.parent) / path if path else page
        if not target.exists():
            found.append(f"{name}: no such file: {link}")
        elif anchor and target.suffix == ".md" and anchor not in anchors(target):
            found.append(f"{name}: no such heading: {link}")
    return found


def main() -> int:
    """Check every page."""
    pages = [
        *ROOT.glob("*.md"),
        ROOT / "llms.txt",
        *(ROOT / "docs").rglob("*.md"),
        *(ROOT / "bindings").glob("*/README.md"),
        ROOT / "cli/README.md",
    ]
    found = [problem for page in pages for problem in problems(page)]
    sys.stdout.write("".join(f"{problem}\n" for problem in found))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
