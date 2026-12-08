"""Blind pairwise LLM judging of two tools' Markdown against the rendered first pages of each document.

  python3 -I judge.py <work dir> <tool A>,<tool B> <id> ... [--model M] [--budget-usd N] [--workers 4]

Each document is judged twice with the two outputs in swapped positions. The judge sees the rendered
pages (<work>/truth/<id>/page-N.png) and both outputs without knowing which tool wrote which, and scores
each output 1 to 5 on completeness, structure, formatting and cleanliness. A tool that produced no output
for a document gets 1 on every dimension, and the other output is still judged against the pages.
Calls go to the model egress of a cf-job run (http://model.internal/v1) with a placeholder key.
Appends one row per call to <work>/results/judge.jsonl and skips calls already there.
"""

import argparse
import base64
import concurrent.futures
import json
import os
import re
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

URL = os.environ.get("JUDGE_URL", "http://model.internal/v1/chat/completions")
PRICE_IN = float(os.environ.get("JUDGE_PRICE_IN", "2.00"))
PRICE_OUT = float(os.environ.get("JUDGE_PRICE_OUT", "10.00"))
DIMENSIONS = ("completeness", "structure", "formatting", "cleanliness")
MARKDOWN_LIMIT = 40_000
NO_OUTPUT = "(no output)"

PROMPT = """You are judging two markdown conversions (A and B) of the same source document.

Ground truth: the document's rendered pages are attached as images (first {pages} pages).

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


def ask(model, content):
    body = json.dumps({"model": model, "max_tokens": 4000, "messages": [{"role": "user", "content": content}]}).encode()
    request = urllib.request.Request(URL, body, {"Content-Type": "application/json", "Authorization": "Bearer egress"})
    for attempt in range(4):
        try:
            with urllib.request.urlopen(request, timeout=600) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt == 3:
                raise RuntimeError(f"HTTP {error.code}: {error.read()[:300].decode('utf-8', 'replace')}") from error
        except (urllib.error.URLError, TimeoutError):
            if attempt == 3:
                raise
        time.sleep(20 * (attempt + 1))


def judge(work, model, doc, first, second):
    pages = sorted((work / "truth" / doc).glob("page-*.png"))
    outputs = {tool: read_output(work, tool, doc) for tool in (first, second)}
    row = {"doc": doc, "format": doc.split("-")[0], "first": first, "second": second, "model": model}
    scores = {tool: dict.fromkeys(DIMENSIONS, 1) for tool in outputs}
    if not pages or all(text is None for text in outputs.values()):
        return row | {"scores": scores, "skipped": "no pages" if not pages else "both outputs empty"}
    content = [{"type": "text", "text": PROMPT.format(pages=len(pages))}]
    for page in pages:
        encoded = base64.b64encode(page.read_bytes()).decode()
        content.append({"type": "image_url", "image_url": {"url": f"data:image/png;base64,{encoded}"}})
    a, b = (clip(outputs[tool] or NO_OUTPUT) for tool in (first, second))
    content.append({"type": "text", "text": f"<output-A>\n{a}\n</output-A>\n\n<output-B>\n{b}\n</output-B>"})
    start = time.time()
    answer = ask(model, content)
    seconds = time.time() - start
    verdict = parse(answer["choices"][0]["message"]["content"])
    usage = answer.get("usage") or {}
    tokens_in, tokens_out = usage.get("prompt_tokens", 0), usage.get("completion_tokens", 0)
    for tool, side in ((first, "a"), (second, "b")):
        if outputs[tool] is not None:
            scores[tool] = verdict[side]
    winner = {"A": first, "B": second, "tie": "tie"}[verdict["winner"]]
    return row | {
        "scores": scores,
        "winner": winner,
        "reason": verdict.get("reason", ""),
        "tokens_in": tokens_in,
        "tokens_out": tokens_out,
        "seconds": round(seconds, 1),
        "cost_usd": (tokens_in * PRICE_IN + tokens_out * PRICE_OUT) / 1e6,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("pair")
    parser.add_argument("ids", nargs="+")
    parser.add_argument("--model", default=os.environ.get("JUDGE_MODEL", "claude-sonnet-5-5"))
    parser.add_argument("--budget-usd", type=float)
    parser.add_argument("--workers", type=int, default=4)
    args = parser.parse_args()
    tool_a, tool_b = args.pair.split(",")
    path = args.work / "results" / "judge.jsonl"
    path.parent.mkdir(parents=True, exist_ok=True)
    earlier = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
    done = {(row["doc"], row["first"], row["second"]) for row in earlier}
    spent = [sum(row.get("cost_usd", 0) for row in earlier)]
    lock = threading.Lock()

    def one(task):
        doc, first, second = task
        with lock:
            if args.budget_usd is not None and spent[0] >= args.budget_usd:
                print(json.dumps({"doc": doc, "first": first, "skipped": "budget reached"}), flush=True)
                return
        try:
            row = judge(args.work, args.model, doc, first, second)
        except Exception as error:
            row = {"doc": doc, "first": first, "second": second, "error": f"{error}"[:300]}
        with lock:
            spent[0] += row.get("cost_usd", 0)
            if "error" not in row:
                with path.open("a") as file:
                    file.write(json.dumps(row) + "\n")
        print(json.dumps({key: value for key, value in row.items() if key != "scores"}), flush=True)

    tasks = [(doc, first, second) for doc in args.ids for first, second in ((tool_a, tool_b), (tool_b, tool_a))]
    with concurrent.futures.ThreadPoolExecutor(args.workers) as pool:
        list(pool.map(one, [task for task in tasks if task not in done]))
    print(f"judge spent ${spent[0]:.4f} in total, model {args.model}")


main()
