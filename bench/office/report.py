"""Aggregates the shards of a run into the leaderboard: per-format judge scores, wins, speed and judge cost.

  python3 -I report.py <results dir>

<results dir> holds the shard folders that run.sh writes, each with results/convert.jsonl
and results/judge.jsonl. Scores are 0 to 100: the mean of the judge's 1-5 rubric as a percentage of
the maximum, averaged over documents; a document where a tool produced nothing counts as 1 on every
dimension. A competitor's score is taken from its own pair with the parser (parser against that tool,
both positions); the parser's score is its mean over its pairs. Speed is the median over documents of
each document's median warm conversion time. A tool only runs on the formats it supports; "-" marks the rest.
"""

import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

DIMENSIONS = ("completeness", "structure", "formatting", "cleanliness")
CONFIG = json.loads(Path(__file__).with_name("tools.json").read_text())
FORMATS = CONFIG["formats"]
TOOLS = CONFIG["tools"]
MANIFEST = Path(__file__).with_name("manifest.tsv")
PUBLISHED = {"docx": 88, "xlsx": 72, "pptx": 74}


def rows(root, name):
    found = []
    for path in sorted(Path(root).glob(f"**/results/{name}")):
        found += [json.loads(line) for line in path.read_text().splitlines() if line]
    return found


def table(header, body):
    return ["| " + " | ".join(header) + " |", "|" + "---|" * len(header), *("| " + " | ".join(map(str, row)) + " |" for row in body)]


def tools_table(convert):
    seen = {row["tool"] for row in convert}
    body = []
    for name, spec in TOOLS.items():
        if name in seen:
            body.append([name, spec["version"], spec.get("timing", "-"), " ".join(spec["formats"])])
    return table(["tool", "version", "speed timed", "formats it runs on"], body)


def speed_tables(convert):
    times = defaultdict(list)
    counts = defaultdict(lambda: defaultdict(int))
    errors = defaultdict(set)
    for row in convert:
        counts[(row["format"], row["tool"])][row["status"]] += 1
        if row["status"] == "ok" and row.get("ms") is not None:
            times[(row["format"], row["tool"])].append(row["ms"])
        if row["status"] != "ok":
            errors[row["tool"]].add(f"{row['status']}: {row.get('error') or 'no Markdown'}")
    tools = [name for name in TOOLS if any(key[1] == name for key in counts)]
    formats = [fmt for fmt in FORMATS if any(key[0] == fmt for key in counts)]
    median = {key: statistics.median(values) for key, values in times.items()}
    speed = []
    for tool in tools:
        cells = [f"{median[(fmt, tool)]:.2f}" if (fmt, tool) in median else "-" for fmt in formats]
        factors = [median[(fmt, tool)] / median[(fmt, "parser")] for fmt in formats if (fmt, tool) in median and (fmt, "parser") in median]
        speed.append([tool, TOOLS[tool]["timing"], *cells, f"{statistics.geometric_mean(factors):.1f}x" if factors else "-"])
    done = [
        [tool, *(f"{counts[(fmt, tool)]['ok']} / {sum(counts[(fmt, tool)].values())}" if (fmt, tool) in counts else "-" for fmt in formats)]
        for tool in tools
    ]
    lines = ["Median warm conversion time per document in ms, median over the documents of a format.", ""]
    lines += table(["tool", "timed", *formats, "vs parser (geo mean)"], speed)
    lines += ["", "Documents converted to non-empty Markdown / documents run (failures and empty output are not timed).", ""]
    lines += table(["tool", *formats], done)
    for tool, reasons in sorted(errors.items()):
        lines += ["", f"{tool} failures: " + "; ".join(sorted(reasons)[:6])]
    return lines, median, counts


def doc_scores(judge, tool):
    per_doc = defaultdict(list)
    for row in judge:
        if tool in row["scores"]:
            per_doc[(row["format"], row["doc"])].append(statistics.fmean(row["scores"][tool][d] for d in DIMENSIONS))
    by_format = defaultdict(list)
    for (fmt, _), values in per_doc.items():
        by_format[fmt].append(statistics.fmean(values))
    return {fmt: statistics.fmean(values) / 5 * 100 for fmt, values in by_format.items()}, {fmt: len(values) for fmt, values in by_format.items()}


def pair_results(judge):
    pairs = defaultdict(list)
    for row in judge:
        other = row["second"] if row["first"] == "parser" else row["first"]
        pairs[other].append(row)
    results = {}
    for tool, pair_rows in pairs.items():
        mine, documents = doc_scores(pair_rows, tool)
        parsers, _ = doc_scores(pair_rows, "parser")
        verdicts = defaultdict(dict)
        for row in pair_rows:
            if "winner" in row:
                verdicts[(row["format"], row["doc"])][row["first"]] = row["winner"]
        wins = defaultdict(lambda: defaultdict(int))
        for (fmt, _), by_order in verdicts.items():
            winners = set(by_order.values())
            wins[fmt]["tie" if len(by_order) < 2 or len(winners) > 1 else next(iter(winners))] += 1
        results[tool] = {"tool": mine, "parser": parsers, "docs": documents, "wins": wins}
    return results


def judge_tables(judge, median, counts):
    results = pair_results(judge)
    formats = [fmt for fmt in FORMATS if any(fmt in result["tool"] for result in results.values())]
    parser_mean = {fmt: statistics.fmean(result["parser"][fmt] for result in results.values() if fmt in result["parser"]) for fmt in formats}
    order = [tool for tool in TOOLS if tool in results]
    lines = [
        "Each competitor's score comes from its own pair with the parser: the judge sees the pages and both outputs, blind, in both positions.",
        "The parser row is its mean over all of its pairs. Scores of different tools are comparable through the parser, not as a ranking of independent runs.",
        "",
    ]
    lines += table(
        ["tool", *formats],
        [["parser", *(f"{parser_mean[fmt]:.1f}" for fmt in formats)]]
        + [[tool, *(f"{results[tool]['tool'][fmt]:.1f}" if fmt in results[tool]["tool"] else "-" for fmt in formats)] for tool in order if tool != "parser"],
    )
    published = ", ".join(f"{fmt} {score}" for fmt, score in PUBLISHED.items())
    lines += ["", f"anydoc's own published scores, against other converters rather than the parser: {published}."]
    for fmt in formats:
        body = []
        for tool in sorted((t for t in order if fmt in results[t]["tool"]), key=lambda t: -results[t]["tool"][fmt]):
            result = results[tool]
            wins = result["wins"][fmt]
            ran = counts.get((fmt, tool), {})
            body.append([
                tool,
                result["docs"][fmt],
                f"{result['tool'][fmt]:.1f}",
                f"{result['parser'][fmt]:.1f}",
                f"{wins[tool]} / {wins['parser']} / {wins['tie']}",
                f"{ran['ok']} / {sum(ran.values())}" if ran else "-",
                f"{median[(fmt, tool)]:.2f}" if (fmt, tool) in median else "-",
            ])
        lines += ["", f"### {fmt}", ""]
        lines += table(["tool", "docs", "tool score", "parser in that pair", "tool wins / parser wins / ties", "converted / run", "median ms"], body)
    lines += ["", "A document counts as a tie when the two position-swapped verdicts disagree."]
    return lines


def usage_lines(judge, failures):
    paid = [row for row in judge if "seconds" in row]
    if not paid:
        return ["No judge calls were made."]
    manifest = [line.split("\t")[:2] for line in MANIFEST.read_text().splitlines() if line and not line.startswith("#")]
    corpus = defaultdict(int)
    for _, fmt in manifest:
        corpus[fmt] += 1
    workers = max(row.get("workers", 1) for row in paid)
    overall = statistics.fmean(row["seconds"] for row in paid)
    seconds = {fmt: statistics.fmean(row["seconds"] for row in paid if row["format"] == fmt) for fmt in FORMATS if any(row["format"] == fmt for row in paid)}
    lines = [
        f"Model {paid[0]['model']}, one `claude -p` call per pair and position, {workers} in parallel. "
        f"{len(paid)} verdicts parsed, {len(failures)} judge failures (left out of the scores).",
        f"{overall:.0f} s per call on average, {statistics.fmean(row['tokens_in'] for row in paid):,.0f} input and "
        f"{statistics.fmean(row['tokens_out'] for row in paid):,.0f} output tokens per call, "
        f"{statistics.fmean(row.get('turns') or 0 for row in paid):.1f} turns, "
        f"${sum(row.get('cost_usd', 0) for row in paid):.2f} reported in total (API-equivalent; a subscription is not billed per call).",
        "",
        "Seconds per call by format: " + ", ".join(f"{fmt} {value:.0f}" for fmt, value in seconds.items()) + ". A format without a call uses the mean over all calls.",
        "",
    ]
    body, total_calls, total_seconds = [], 0, 0.0
    for tool, spec in TOOLS.items():
        if tool == "parser" or spec["kind"] == "baseline":
            continue
        share = {fmt: corpus[fmt] for fmt in FORMATS if fmt in spec["formats"] and corpus[fmt]}
        count = 2 * sum(share.values())
        time_needed = 2 * sum(number * seconds.get(fmt, overall) for fmt, number in share.items())
        total_calls, total_seconds = total_calls + count, total_seconds + time_needed
        body.append([tool, sum(share.values()), count, f"{time_needed / workers / 60:.0f} min"])
        if tool == "anydoc":
            anydoc = (count, time_needed)
    lines += table(["parser against", "documents", "calls", f"projected wall time ({workers} in parallel)"], body)
    lines += ["", f"Projected, parser against anydoc on the full corpus: {anydoc[0]} calls, {anydoc[1] / workers / 3600:.1f} h."]
    lines += [f"Projected, every tool on every format it supports: {total_calls} calls, {total_seconds / workers / 3600:.1f} h."]
    lines += ["A pair where a tool has no output sends less text, so failures make the real time a little shorter."]
    return lines


def main():
    root = sys.argv[1]
    convert, judge, failures = rows(root, "convert.jsonl"), rows(root, "judge.jsonl"), rows(root, "judge-failures.jsonl")
    speed, median, counts = speed_tables(convert)
    out = ["## Tools", "", *tools_table(convert), "", "## Speed", "", *speed, "", "## Judge scores (0-100)", ""]
    out += judge_tables(judge, median, counts) if judge else ["No judge rows."]
    out += ["", "## Judge usage", "", *usage_lines(judge, failures)]
    text = "\n".join(out) + "\n"
    (Path(root) / "report.md").write_text(text)
    print(text)


main()
