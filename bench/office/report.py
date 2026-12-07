"""Aggregates the shards of a run into per-format scores, speed and judge cost.

  python3 -I report.py <results dir>

<results dir> holds the shard folders that `cf-job get` downloads, each with results/convert.jsonl
and results/judge.jsonl. Scores are 0 to 100: the mean of the judge's 1-5 rubric as a percentage of
the maximum, averaged over documents; a document where a tool produced nothing counts as 1 on every
dimension. Speed is the median over documents of each document's median warm conversion time.
"""

import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

DIMENSIONS = ("completeness", "structure", "formatting", "cleanliness")
MANIFEST = Path(__file__).with_name("manifest.tsv")
PUBLISHED = {"docx": 88, "xlsx": 72, "pptx": 74}


def rows(root, name):
    found = []
    for path in sorted(Path(root).glob(f"**/results/{name}")):
        found += [json.loads(line) for line in path.read_text().splitlines() if line]
    return found


def speed_table(convert):
    by = defaultdict(lambda: defaultdict(list))
    status = defaultdict(lambda: defaultdict(lambda: defaultdict(int)))
    errors = defaultdict(set)
    for row in convert:
        status[row["format"]][row["tool"]][row["status"]] += 1
        if row["status"] == "ok" and row.get("ms") is not None:
            by[row["format"]][row["tool"]].append(row["ms"])
        if row["status"] != "ok":
            errors[row["tool"]].add(f"{row['status']}: {row.get('error') or 'no Markdown'}")
    tools = sorted({row["tool"] for row in convert})
    lines = ["| format | " + " | ".join(f"{t} ok / docs | {t} median ms" for t in tools) + " |", "|---|" + "---|---|" * len(tools)]
    for fmt in sorted(status):
        cells = []
        for tool in tools:
            counts = status[fmt][tool]
            times = by[fmt][tool]
            cells += [f"{counts['ok']} / {sum(counts.values())}", f"{statistics.median(times):.2f}" if times else "-"]
        lines.append(f"| {fmt} | " + " | ".join(cells) + " |")
    for tool, reasons in sorted(errors.items()):
        lines += ["", f"{tool} failures: " + "; ".join(sorted(reasons)[:6])]
    return lines


def doc_scores(judge, tool):
    per_doc = defaultdict(list)
    for row in judge:
        if tool in row["scores"]:
            per_doc[(row["format"], row["doc"])].append(statistics.fmean(row["scores"][tool][d] for d in DIMENSIONS))
    by_format = defaultdict(list)
    for (fmt, _), values in per_doc.items():
        by_format[fmt].append(statistics.fmean(values))
    return {fmt: statistics.fmean(values) / 5 * 100 for fmt, values in by_format.items()}, by_format


def pair_tables(judge):
    pairs = defaultdict(list)
    for row in judge:
        pairs[tuple(sorted((row["first"], row["second"])))].append(row)
    lines = []
    for (x, y), pair_rows in sorted(pairs.items()):
        sx, nx = doc_scores(pair_rows, x)
        sy, _ = doc_scores(pair_rows, y)
        wins = defaultdict(lambda: defaultdict(int))
        verdicts = defaultdict(dict)
        for row in pair_rows:
            if "winner" in row:
                verdicts[(row["format"], row["doc"])][row["first"]] = row["winner"]
        for (fmt, _), by_order in verdicts.items():
            winners = set(by_order.values())
            wins[fmt]["tie" if len(by_order) < 2 or len(winners) > 1 else next(iter(winners))] += 1
        lines += ["", f"### {x} vs {y}", "", f"| format | docs | {x} | {y} | {x} wins | {y} wins | ties | published anydoc |", "|---|---|---|---|---|---|---|---|"]
        for fmt in sorted(sx):
            published = PUBLISHED.get(fmt, "-")
            lines.append(f"| {fmt} | {len(nx[fmt])} | {sx[fmt]:.1f} | {sy[fmt]:.1f} | {wins[fmt][x]} | {wins[fmt][y]} | {wins[fmt]['tie']} | {published} |")
        lines.append("")
        lines.append("A pair counts as a tie when the two position-swapped verdicts disagree.")
    return lines


def cost_lines(judge):
    paid = [row for row in judge if "cost_usd" in row]
    if not paid:
        return ["No judge calls were made."]
    corpus = [line.split("\t")[0] for line in MANIFEST.read_text().splitlines() if line and not line.startswith("#")]
    lines = [f"Model {paid[0]['model']}. A document is two calls. A pair where one tool has no output sends less text, so judge a pair with two outputs for the realistic cost."]
    pairs = defaultdict(list)
    for row in paid:
        pairs[tuple(sorted((row["first"], row["second"])))].append(row)
    for (x, y), pair_rows in sorted(pairs.items()):
        per_call = statistics.fmean(row["cost_usd"] for row in pair_rows)
        lines += [
            "",
            f"{x} vs {y}: {len(pair_rows)} calls on {len({row['doc'] for row in pair_rows})} documents, "
            f"{statistics.fmean(row['tokens_in'] for row in pair_rows):,.0f} input and {statistics.fmean(row['tokens_out'] for row in pair_rows):,.0f} output tokens per call, "
            f"{statistics.fmean(row['seconds'] for row in pair_rows):.0f} s per call, ${per_call:.4f} per call, ${2 * per_call:.4f} per document.",
            f"Projected for the full corpus of {len(corpus)} documents: ${2 * per_call * len(corpus):.2f} per run.",
        ]
    return lines


def main():
    root = sys.argv[1]
    convert, judge = rows(root, "convert.jsonl"), rows(root, "judge.jsonl")
    out = ["## Conversion and speed", "", *speed_table(convert), "", "## Judge scores (0-100)"]
    out += pair_tables(judge) if judge else ["", "No judge rows."]
    out += ["", "## Judge cost", "", *cost_lines(judge)]
    text = "\n".join(out) + "\n"
    (Path(root) / "report.md").write_text(text)
    print(text)


main()
