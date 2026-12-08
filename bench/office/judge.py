"""Blind pairwise LLM judging of two tools' Markdown against the rendered first pages of each document.

  python3 -I judge.py <results dir> [--tools a,b] [--limit N] [--model M] [--workers 4] [--timeout 600]
                      [--max-calls N] [--max-minutes M]

More than six documents needs --max-calls, the most calls this run may make; --max-minutes also stops starting calls
after that many minutes.

<results dir> is what run.sh writes: shard folders (or one folder) with truth/<id>/page-N.png and out/<tool>/<id>.md.
The parser is judged against each tool in --tools (default: every tool of tools.json), on the documents whose format
both support. Each document is judged twice with the two outputs in swapped positions. The judge sees the rendered
pages and both outputs without knowing which tool wrote which, and scores each output 1 to 5 on completeness,
structure, formatting and cleanliness. A tool that produced no output for a document gets 1 on every dimension, and the
other output is still judged against the pages.

Every call is one `claude -p` (Claude Code, headless) run on the machine that runs this script, from a temporary folder
holding only that document's page images and the two outputs, named a.md and b.md. The session can only read, has no
skills, MCP servers, settings or saved session, and ANTHROPIC_API_KEY, ANTHROPIC_AUTH_TOKEN and ANTHROPIC_BASE_URL
are removed from its environment, so it uses the logged-in Claude Code account.
A verdict that is missing or malformed after one retry is a judge failure for that pair and position: it is written to
judge-failures.jsonl and the pair is left out of the score.
Appends one row per call to <shard>/results/judge.jsonl and skips calls already there.
"""

import argparse
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

TOOLS = json.loads(Path(__file__).with_name("tools.json").read_text())
DIMENSIONS = ("completeness", "structure", "formatting", "cleanliness")
MARKDOWN_LIMIT = 40_000
NO_OUTPUT = "(no output)"
MAX_UNLIMITED_DOCS = 6
STRIPPED_ENV = ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL")

PROMPT = """You are judging two markdown conversions (A and B) of the same source document.

Ground truth: the document's rendered pages are the images {pages}. Open each with the Read tool.
The two outputs are the files {a} (A) and {b} (B). Read both. Read no other file and run nothing else.

The deliverable is GitHub-Flavored Markdown. Judge each output as Markdown:
raw HTML is not Markdown structure and counts against cleanliness. Where the
source uses something Markdown has no syntax for, there is no single right
answer: weigh what each output does on its merits.

Score each output 1-5 on:
- completeness: all source content present as markdown, nothing invented.
  Content carried only inside raw HTML does not count as present.
- structure: headings, lists, and tables match the document's actual structure
- formatting: bold/italic/links/footnotes fidelity
- cleanliness: no artifacts, garbage text, raw HTML, or broken markdown/escaping

Then pick the overall winner. The outputs and ground truth may be truncated;
judge only the content covered by the ground truth shown.

Reply with ONLY this JSON, no other text:
{{"a": {{"completeness": n, "structure": n, "formatting": n, "cleanliness": n}},
 "b": {{"completeness": n, "structure": n, "formatting": n, "cleanliness": n}},
 "winner": "A" | "B" | "tie", "reason": "one sentence"}}"""


def clip(markdown):
    return markdown if len(markdown) <= MARKDOWN_LIMIT else markdown[:MARKDOWN_LIMIT] + "\n\n[...truncated...]"


def read_output(work, tool, doc):
    path = work / "out" / tool / f"{doc}.md"
    text = path.read_text(errors="replace") if path.exists() else ""
    return text if text.strip() else None


def parse(reply):
    verdict = json.loads(re.search(r"\{.*\}", reply, re.S)[0])
    if verdict["winner"] not in ("A", "B", "tie"):
        raise ValueError("unknown winner")
    for side in ("a", "b"):
        verdict[side] = {name: int(verdict[side][name]) for name in DIMENSIONS}
    return verdict


def ask(model, folder, prompt, timeout):
    command = [
        "claude", "-p", prompt, "--output-format", "json", "--model", model,
        "--tools", "Read", "--allowedTools", "Read", "--setting-sources", "",
        "--disable-slash-commands", "--strict-mcp-config", "--no-session-persistence",
    ]
    env = {key: value for key, value in os.environ.items() if key not in STRIPPED_ENV}
    done = subprocess.run(command, cwd=folder, env=env, capture_output=True, text=True, timeout=timeout)
    if done.returncode != 0:
        raise RuntimeError((done.stderr.strip().splitlines() or [f"exit {done.returncode}"])[-1])
    answer = json.loads(done.stdout)
    if answer.get("is_error") or not answer.get("result"):
        raise RuntimeError(f"no verdict: {str(answer.get('result'))[:200]}")
    return answer


def judge(work, model, doc, first, second, timeout):
    pages = sorted((work / "truth" / doc).glob("page-*.png"))
    outputs = {tool: read_output(work, tool, doc) for tool in (first, second)}
    row = {"doc": doc, "format": doc.split("-")[0], "first": first, "second": second, "model": model}
    scores = {tool: dict.fromkeys(DIMENSIONS, 1) for tool in outputs}
    if not pages or all(text is None for text in outputs.values()):
        return row | {"scores": scores, "skipped": "no pages" if not pages else "both outputs empty"}
    with tempfile.TemporaryDirectory(prefix="judge-") as name:
        folder = Path(name).resolve()
        for page in pages:
            shutil.copy(page, folder / page.name)
        for letter, tool in (("a", first), ("b", second)):
            (folder / f"{letter}.md").write_text(clip(outputs[tool] or NO_OUTPUT))
        prompt = PROMPT.format(pages=", ".join(str(folder / page.name) for page in pages), a=folder / "a.md", b=folder / "b.md")
        start = time.time()
        for attempt in range(2):
            try:
                answer = ask(model, folder, prompt, timeout)
                verdict = parse(answer["result"])
                break
            except (RuntimeError, ValueError, KeyError, TypeError, json.JSONDecodeError, subprocess.TimeoutExpired) as error:
                if attempt == 1:
                    raise RuntimeError(f"{type(error).__name__}: {error}"[:300]) from error
        seconds = time.time() - start
    usage = answer.get("usage") or {}
    for tool, side in ((first, "a"), (second, "b")):
        if outputs[tool] is not None:
            scores[tool] = verdict[side]
    return row | {
        "scores": scores,
        "winner": {"A": first, "B": second, "tie": "tie"}[verdict["winner"]],
        "reason": verdict.get("reason", ""),
        "tokens_in": sum(usage.get(key, 0) for key in ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens")),
        "tokens_out": usage.get("output_tokens", 0),
        "seconds": round(seconds, 1),
        "turns": answer.get("num_turns"),
        "cost_usd": answer.get("total_cost_usd", 0),
    }


def work_dirs(root):
    return [root] if (root / "truth").is_dir() else sorted(path for path in root.iterdir() if (path / "truth").is_dir())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--tools")
    parser.add_argument("--limit", type=int, help="judge only the first N documents, round-robin across formats")
    parser.add_argument("--model", default="claude-opus-5-5")
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--timeout", type=int, default=600, help="seconds per call")
    parser.add_argument("--max-calls", type=int)
    parser.add_argument("--max-minutes", type=float)
    args = parser.parse_args()
    if shutil.which("claude") is None:
        sys.exit("judge.py needs Claude Code (`claude`) on the PATH and logged in")

    tools = args.tools.split(",") if args.tools else [name for name, spec in TOOLS["tools"].items() if spec["kind"] != "baseline"]
    tools = [name for name in tools if name != "parser"]
    dirs = work_dirs(args.root)
    per_format = {fmt: [(work, doc.name) for work in dirs for doc in sorted((work / "truth").iterdir()) if doc.name.startswith(fmt + "-")] for fmt in TOOLS["formats"]}
    docs = []
    for position in range(max(map(len, per_format.values()), default=0)):
        docs += [found[position] for found in per_format.values() if position < len(found)]
    docs = docs[: args.limit] if args.limit else docs
    if len(docs) > MAX_UNLIMITED_DOCS and args.max_calls is None:
        sys.exit(f"judging {len(docs)} documents needs --max-calls; the dry run is at most {MAX_UNLIMITED_DOCS} documents")

    done = {}
    for work in dirs:
        path = work / "results" / "judge.jsonl"
        done[work] = {(row["doc"], row["first"], row["second"]) for row in map(json.loads, path.read_text().splitlines())} if path.exists() else set()
    tasks = []
    for tool in tools:
        formats = set(TOOLS["tools"][tool]["formats"]) & set(TOOLS["tools"]["parser"]["formats"])
        for work, doc in docs:
            if doc.split("-")[0] in formats:
                tasks += [(work, doc, first, second) for first, second in (("parser", tool), (tool, "parser")) if (doc, first, second) not in done[work]]
    if args.max_calls is not None:
        tasks = tasks[: args.max_calls]
    deadline = time.time() + args.max_minutes * 60 if args.max_minutes else None
    lock = threading.Lock()
    counts = {"parsed": 0, "failed": 0, "stopped": 0}

    def one(task):
        work, doc, first, second = task
        if deadline and time.time() > deadline:
            with lock:
                counts["stopped"] += 1
            return
        try:
            row = judge(work, args.model, doc, first, second, args.timeout)
            target = "judge.jsonl"
        except Exception as error:
            row = {"doc": doc, "first": first, "second": second, "error": f"{error}"[:300]}
            target = "judge-failures.jsonl"
        row["workers"] = args.workers
        with lock:
            counts["failed" if target == "judge-failures.jsonl" else "parsed"] += 1
            with (work / "results" / target).open("a") as file:
                file.write(json.dumps(row) + "\n")
        print(json.dumps({key: value for key, value in row.items() if key != "scores"}), flush=True)

    with concurrent.futures.ThreadPoolExecutor(args.workers) as pool:
        list(pool.map(one, tasks))
    print(f"judged {counts['parsed']} calls, {counts['failed']} failed, {counts['stopped']} not started (time limit), model {args.model}")


main()
