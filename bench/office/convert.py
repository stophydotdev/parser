"""Converts documents with every tool in tools.json that supports their format, and times the conversions.

  PARSER_BIN=... ANYDOC_BIN=... python3 -I convert.py <docs dir> <work dir> <id> ...

Three kinds of tool, three ways of timing, each reported as `timing` in tools.json:
  example  the parser and anydoc `convert` examples report their own conversion time on stderr
           (`converted <file> in <n>ms`): in-process, without process start or file reads
  library  a Python worker (this file with --worker, run by the tool's own virtualenv) imports the library
           and builds its converter once, then times each call: in-process, without interpreter start
  process  pandoc and soffice are timed around the whole process, spawn included
Each document runs once cold and ITERS more times warm; the reported time is the median of the warm runs.
A tool is only run on the formats it lists. Writes <work>/out/<tool>/<id>.md and one row per tool and
document to <work>/results/convert.jsonl.
"""

import json
import os
import queue
import re
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

TOOLS = json.loads(Path(__file__).with_name("tools.json").read_text())["tools"]
BINARIES = {"parser": os.environ.get("PARSER_BIN"), "anydoc": os.environ.get("ANYDOC_BIN")}
VENVS = Path(os.environ.get("VENVS", "/work/tools/venvs"))
ITERS = int(os.environ.get("ITERS", "5"))
TIMEOUT = 300
REPORTED = re.compile(r" in ([\d.]+)ms")


def last_line(text, fallback):
    return (text.strip().splitlines() or [fallback])[-1][:300]


def example_once(tool):
    def once(path):
        try:
            done = subprocess.run([BINARIES[tool], str(path)], capture_output=True, timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            raise RuntimeError(f"timed out after {TIMEOUT} s")
        stderr = done.stderr.decode("utf-8", "replace")
        if done.returncode != 0:
            raise RuntimeError(last_line(stderr, f"exit {done.returncode}"))
        reported = REPORTED.search(stderr)
        if not reported:
            raise RuntimeError("no conversion time reported")
        return done.stdout, float(reported[1])

    return once


def process_once(tool):
    spec = TOOLS[tool]
    scratch = Path(tempfile.mkdtemp(prefix=f"{tool}-"))

    def once(path):
        argv = [part.format(file=path, out=scratch) for part in spec["argv"]]
        start = time.perf_counter()
        try:
            done = subprocess.run(argv, capture_output=True, timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            raise RuntimeError(f"timed out after {TIMEOUT} s")
        milliseconds = (time.perf_counter() - start) * 1000
        if done.returncode != 0:
            raise RuntimeError(last_line(done.stderr.decode("utf-8", "replace"), f"exit {done.returncode}"))
        if spec["output"] == "stdout":
            return done.stdout, milliseconds
        produced = scratch / f"{Path(path).stem}.md"
        if not produced.exists():
            raise RuntimeError(last_line(done.stderr.decode("utf-8", "replace"), "no output file"))
        markdown = produced.read_bytes()
        produced.unlink()
        return markdown, milliseconds

    return once


def library(tool):
    if tool == "docling":
        from docling.document_converter import DocumentConverter

        converter = DocumentConverter()
        return lambda path: converter.convert(path).document.export_to_markdown()
    if tool == "markitdown":
        from markitdown import MarkItDown

        converter = MarkItDown()
        return lambda path: converter.convert(str(path)).markdown
    if tool == "unstructured":
        from unstructured.partition.auto import partition
        from unstructured.staging.base import elements_to_md

        return lambda path: elements_to_md(partition(filename=str(path)))
    if tool == "kreuzberg":
        from kreuzberg import ExtractionConfig, extract_file_sync

        config = ExtractionConfig(output_format="markdown")
        return lambda path: extract_file_sync(str(path), config=config).content
    if tool == "mammoth":
        import mammoth

        def convert_docx(path):
            with open(path, "rb") as file:
                return mammoth.convert_to_markdown(file).value

        return convert_docx
    raise SystemExit(f"no library adapter for {tool}")


def library_once(tool):
    convert_one = library(tool)

    def once(path):
        start = time.perf_counter()
        markdown = convert_one(path)
        milliseconds = (time.perf_counter() - start) * 1000
        return (markdown or "").encode(), milliseconds

    return once


def measure(once, path):
    markdown, _ = once(path)
    return markdown, statistics.median(once(path)[1] for _ in range(ITERS))


def row_for(tool, doc, markdown, milliseconds, error, out):
    row = {"doc": doc, "format": doc.split("-")[0], "tool": tool}
    if markdown is not None:
        out.mkdir(parents=True, exist_ok=True)
        (out / f"{doc}.md").write_bytes(markdown)
    empty = markdown is not None and not markdown.strip()
    return row | {"status": "error" if error else "empty" if empty else "ok", "ms": milliseconds, "error": error}


def convert_all(tool, once, docs, ids, out, emit):
    for doc in ids:
        path = next(docs.glob(f"{doc}.*"), None)
        if path is None:
            emit(row_for(tool, doc, None, None, "not downloaded", out))
            continue
        markdown = milliseconds = error = None
        try:
            markdown, milliseconds = measure(once, path)
        except Exception as failure:
            error = last_line(f"{type(failure).__name__}: {failure}", "failed")
        emit(row_for(tool, doc, markdown, milliseconds, error, out))


def run_worker(tool, docs, work, ids):
    pending, rows = list(ids), []
    while pending:
        errors = tempfile.TemporaryFile()
        worker = subprocess.Popen(
            [str(VENVS / tool / "bin" / "python"), "-I", __file__, "--worker", tool, str(docs), str(work), *pending],
            stdout=subprocess.PIPE,
            stderr=errors,
            text=True,
        )
        lines = queue.Queue()

        def pump():
            for line in worker.stdout:
                lines.put(line)
            lines.put(None)

        threading.Thread(target=pump, daemon=True).start()
        failure = None
        while pending:
            try:
                line = lines.get(timeout=TIMEOUT)
            except queue.Empty:
                failure = f"timed out after {TIMEOUT} s"
                break
            if line is None:
                errors.seek(0)
                failure = last_line(errors.read().decode("utf-8", "replace"), "worker exited")
                break
            rows.append(json.loads(line))
            print(line, end="", flush=True)
            pending.pop(0)
        worker.kill()
        worker.wait()
        if pending and failure:
            row = row_for(tool, pending.pop(0), None, None, failure, work / "out" / tool)
            rows.append(row)
            print(json.dumps(row), flush=True)
    return rows


def main():
    if sys.argv[1] == "--worker":
        tool, docs, work, ids = sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4]), sys.argv[5:]
        convert_all(tool, library_once(tool), docs, ids, work / "out" / tool, lambda row: print(json.dumps(row), flush=True))
        return
    docs, work, ids = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3:]
    only = os.environ.get("TOOLS", "").split(",") if os.environ.get("TOOLS") else None
    (work / "results").mkdir(parents=True, exist_ok=True)
    rows = []

    def emit(row):
        rows.append(row)
        print(json.dumps(row), flush=True)

    for tool, spec in TOOLS.items():
        if spec["kind"] == "baseline" or (only and tool not in only):
            continue
        mine = [doc for doc in ids if doc.split("-")[0] in spec["formats"]]
        if spec["kind"] == "library":
            rows += run_worker(tool, docs, work, mine)
            continue
        once = example_once(tool) if spec["kind"] == "example" else process_once(tool)
        convert_all(tool, once, docs, mine, work / "out" / tool, emit)
    with (work / "results" / "convert.jsonl").open("w") as file:
        file.writelines(json.dumps(row) + "\n" for row in rows)


main()
