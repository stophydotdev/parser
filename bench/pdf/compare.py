"""Compares PDF readers with pdftotext: words, order, table rows, time and peak memory.

Usage: compare.py <pdf folder> <manifest> <runs> <name=binary>...
Each binary takes a PDF path and prints its Markdown.
"""

import re
import subprocess
import sys
import tempfile
import unicodedata
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

MARKUP = re.compile(r"<br\s*/?>|</?t[a-z]+[^>]*>|&nbsp;|[|*_`#\\]")
VALUE = re.compile(r"[-–−+(]*\s?[$€£]?\s?[-–−+(]*\d[\d,.]*\s?[)%]*[a-z*†‡]?|[-–—−]+|n\.?a\.?", re.IGNORECASE)
WIDE = re.compile(r"([\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff])")
LAUNCHER = """
import os, sys, time
start = time.perf_counter()
quiet = [(os.POSIX_SPAWN_OPEN, 2, os.devnull, os.O_WRONLY, 0)]
child = os.posix_spawn(sys.argv[1], sys.argv[1:], os.environ, file_actions=quiet)
usage = os.wait4(child, 0)[2]
print(time.perf_counter() - start, usage.ru_maxrss, file=sys.stderr)
"""
ENTITIES = {"&lt;": "<", "&gt;": ">", "&amp;": "&"}


def words(text):
    text = MARKUP.sub(" ", text)
    for entity, char in ENTITIES.items():
        text = text.replace(entity, char)
    text = WIDE.sub(r" \1 ", unicodedata.normalize("NFKC", text))
    kept = ("".join(char for char in word if char.isalnum()) for word in text.split())
    return [word for word in kept if word]


def reference_rows(layout):
    """Lines with a label and two or more numbers, or four or more numbers, set apart by spaces."""
    rows = []
    for line in layout.splitlines():
        cells = [cell.strip(" .$") for cell in re.split(r"\s{2,}|(?:\s?\.){3,}", line)]
        cells = [cell for cell in cells if any(char.isalnum() for char in cell)]
        labels = [cell for cell in cells if not VALUE.fullmatch(cell)]
        labeled = len(labels) == 1 and labels[0] in cells[:2] and any(map(str.isalpha, labels[0]))
        numbers = len(cells) - len(labels)
        if numbers >= 2 and labeled or numbers >= 4 and not labels:
            rows.append(words(" ".join(cells)))
    return rows


def output_lines(markdown):
    """The words of each line, with a row of an HTML table as one line."""
    markdown = re.sub(
        r"<table.*?</table>",
        lambda table: table[0].replace("\n", " ").replace("</tr>", "\n"),
        markdown,
        flags=re.DOTALL,
    )
    return "\n".join(f" {' '.join(words(line))} " for line in markdown.splitlines())


def rows_kept(rows, markdown):
    """Rows whose words stand together, in order and with nothing between, on one line."""
    text = output_lines(markdown)
    return sum(f" {' '.join(row)} " in text for row in rows)


def share(found, wanted):
    total = sum(wanted.values())
    return sum((found & wanted).values()) / total if total else 1.0


def run(binary, pdf):
    """Runs through a small process, because a child's peak starts at the size of its parent."""
    with tempfile.TemporaryFile() as output:
        command = [sys.executable, "-I", "-S", "-c", LAUNCHER, binary, pdf]
        process = subprocess.run(command, stdout=output, stderr=subprocess.PIPE, check=True)
        seconds, peak = map(float, process.stderr.split()[-2:])
        output.seek(0)
        return output.read().decode("utf-8", "replace"), seconds, peak / 1024


def reference(pdf):
    def text(*options):
        command = ["pdftotext", *options, pdf, "-"]
        return subprocess.run(command, capture_output=True, check=True).stdout.decode("utf-8", "replace")

    plain = words(text())
    return Counter(plain), Counter(zip(plain, plain[1:])), reference_rows(text("-layout"))


def main():
    folder, manifest, runs = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3])
    readers = [argument.split("=", 1) for argument in sys.argv[4:]]
    names = [line.split("\t")[0] for line in manifest.read_text().splitlines()]
    pdfs = [str(folder / f"{name}.pdf") for name in names]
    with ThreadPoolExecutor() as pool:
        references = list(pool.map(reference, pdfs))
    for reader, binary in readers:
        print(f"\n{reader}\n{'file':24}{'words':>7}{'order':>7}{'rows':>12}{'time':>8}{'peak':>8}")
        totals = [0.0, 0.0, 0, 0, 0.0, 0.0]
        for name, pdf, (found, pairs, rows) in zip(names, pdfs, references):
            results = [run(binary, pdf) for _ in range(runs)]
            markdown = results[0][0]
            seconds = sorted(result[1] for result in results)[runs // 2]
            peak = max(result[2] for result in results)
            ours = words(markdown)
            measured = (
                share(Counter(ours), found),
                share(Counter(zip(ours, ours[1:])), pairs),
                rows_kept(rows, markdown),
                len(rows),
            )
            totals = [a + b for a, b in zip(totals[:4], measured)] + [max(totals[4], seconds), max(totals[5], peak)]
            print(f"{name:24}{measured[0]:7.1%}{measured[1]:7.1%}{measured[2]:6}/{len(rows):<5}{seconds:7.2f}s{peak:6.0f}MB")
        count = len(names)
        print(
            f"{'mean, sum or most':24}{totals[0] / count:7.1%}{totals[1] / count:7.1%}"
            f"{totals[2]:6}/{totals[3]:<5}{totals[4]:7.2f}s{totals[5]:6.0f}MB"
        )


main()
