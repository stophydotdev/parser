"""Converts documents with each tool and times the conversions.

  PARSER_BIN=... ANYDOC_BIN=... python3 -I convert.py <docs dir> <work dir> <id> ...

Both tools are examples that print Markdown on stdout and `converted <file> in <n>ms` on stderr, so
the time is the conversion itself, without process start or file reads. Each document runs once cold
and ITERS more times warm; the reported time is the median of the warm runs.
Writes <work>/out/<tool>/<id>.md and one row per tool and document to <work>/results/convert.jsonl.
"""

import json
import os
import re
import statistics
import subprocess
import sys
from pathlib import Path

TOOLS = {"parser": os.environ.get("PARSER_BIN"), "anydoc": os.environ.get("ANYDOC_BIN")}
ITERS = int(os.environ.get("ITERS", "5"))
TIMEOUT = 180
REPORTED = re.compile(r" in ([\d.]+)ms")


def run(binary, path):
    try:
        done = subprocess.run([binary, str(path)], capture_output=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return None, None, f"timed out after {TIMEOUT} s"
    stderr = done.stderr.decode("utf-8", "replace").strip()
    if done.returncode != 0:
        return None, None, (stderr.splitlines() or [f"exit {done.returncode}"])[-1][:300]
    reported = REPORTED.search(stderr)
    if not reported:
        return None, None, "no conversion time reported"
    return done.stdout, float(reported[1]), None


def convert(binary, path):
    markdown, _, error = run(binary, path)
    if error:
        return None, None, error
    times = []
    for _ in range(ITERS):
        _, milliseconds, error = run(binary, path)
        if error:
            return markdown, None, error
        times.append(milliseconds)
    return markdown, statistics.median(times), None


def main():
    docs, work, ids = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3:]
    (work / "results").mkdir(parents=True, exist_ok=True)
    rows = []
    for doc in ids:
        path = next(docs.glob(f"{doc}.*"), None)
        for tool, binary in TOOLS.items():
            row = {"doc": doc, "format": doc.split("-")[0], "tool": tool}
            if path is None:
                row |= {"status": "error", "error": "not downloaded"}
            else:
                markdown, milliseconds, error = convert(binary, path)
                if markdown is not None:
                    out = work / "out" / tool
                    out.mkdir(parents=True, exist_ok=True)
                    (out / f"{doc}.md").write_bytes(markdown)
                empty = markdown is not None and not markdown.strip()
                row |= {"status": "error" if error else "empty" if empty else "ok", "ms": milliseconds, "error": error}
            print(json.dumps(row), flush=True)
            rows.append(row)
    with (work / "results" / "convert.jsonl").open("w") as file:
        file.writelines(json.dumps(row) + "\n" for row in rows)


main()
