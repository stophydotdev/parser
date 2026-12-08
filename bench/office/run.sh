#!/bin/bash
# Runs the office benchmark and prints the per-format leaderboard: judge score, wins, speed.
# Conversion, rendering and timing run in Docker; the judge runs afterwards on this machine through Claude Code.
#
#   bench/office/run.sh --out DIR [--limit N] [--tools a,b] [--shards S]
#                       [--judge [--max-calls N] [--max-minutes M] [--workers W] [--model M]]
#
# --out DIR        where the results go; a new or empty directory (required)
# --limit N        the first N documents of the manifest, taken round-robin across formats (default: all)
# --tools a,b      the competitors to convert, time and judge against the parser (default: every tool of tools.json)
# --shards S       containers to run side by side (default 1). Shards share the machine's CPUs, so speed numbers are only
#                  comparable between runs with the same count; use 1 for a speed table
# --judge          also run the judge (judge.py). More than 6 documents needs --max-calls
# --max-calls N    the most judge calls to make
# --max-minutes M  start no judge call after M minutes
# --workers W      judge calls in parallel (default 4)
# --model M        judge model (default in judge.py)
set -euo pipefail
cd "$(dirname "$0")/../.."
limit=0 judge=0 tools= shards=1 out= max_calls= max_minutes= workers= model=
while (($#)); do
  case $1 in
    --out) out=$2; shift 2 ;;
    --limit) limit=$2; shift 2 ;;
    --tools) tools=$2; shift 2 ;;
    --shards) shards=$2; shift 2 ;;
    --judge) judge=1; shift ;;
    --max-calls) max_calls=$2; shift 2 ;;
    --max-minutes) max_minutes=$2; shift 2 ;;
    --workers) workers=$2; shift 2 ;;
    --model) model=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[[ -n $out ]] || { echo "--out DIR is required" >&2; exit 2; }
mkdir -p "$out"
out=$(cd "$out" && pwd)
[[ -z $(ls -A "$out") ]] || { echo "$out is not empty: results go in a new directory" >&2; exit 2; }

plan=$(mktemp -d)
trap 'rm -rf "$plan"' EXIT
python3 -I - "$limit" "$tools" bench/office/manifest.tsv bench/office/tools.json "$plan" <<'PY'
import json, sys
limit, tools, manifest, config, plan = sys.argv[1:]
config = json.load(open(config))
chosen = tools.split(",") if tools else [name for name, spec in config["tools"].items() if spec["kind"] != "baseline"]
for name in chosen:
    if name not in config["tools"]:
        sys.exit(f"unknown tool {name}: known tools are {', '.join(config['tools'])}")
chosen = ["parser"] + [name for name in chosen if name != "parser"]
rows = [line.split("\t") for line in open(manifest) if line.strip() and not line.startswith("#")]
by_format = {fmt: [row[0] for row in rows if row[1] == fmt] for fmt in config["formats"]}
ordered = []
for position in range(max(map(len, by_format.values()))):
    ordered += [ids[position] for ids in by_format.values() if position < len(ids)]
if int(limit):
    ordered = ordered[: int(limit)]
open(f"{plan}/docs.txt", "w").write("\n".join(ordered) + "\n")
open(f"{plan}/tools", "w").write(",".join(chosen))
PY
tools=$(<"$plan/tools")
docs=$(wc -l < "$plan/docs.txt")
if ((judge && docs > 6)) && [[ -z $max_calls ]]; then
  echo "judging $docs documents needs --max-calls; the judge dry run is at most 6 documents (--limit 6)" >&2
  exit 2
fi
if ((judge)); then
  command -v claude > /dev/null || { echo "--judge needs Claude Code (claude) on the PATH" >&2; exit 2; }
fi
((shards <= docs)) || shards=$docs

image=${BENCH_IMAGE:-parser-office-bench}
docker build -f bench/office/Dockerfile -t "$image" .

pids=()
for ((shard = 0; shard < shards; shard++)); do
  mkdir -p "$out/$shard"
  ids=$(awk -v s="$shard" -v n="$shards" '(NR - 1) % n == s' "$plan/docs.txt" | tr '\n' ' ')
  docker run --rm --user "$(id -u):$(id -g)" --cap-drop ALL --security-opt no-new-privileges \
    -e HOME=/tmp -e TOOLS="$tools" -v "$out/$shard:/out" "$image" $ids > "$out/$shard/log.txt" 2>&1 &
  pids+=($!)
done
status=0
for pid in "${pids[@]}"; do wait "$pid" || status=$?; done

if ((judge)); then
  python3 -I bench/office/judge.py "$out" --tools "$tools" ${max_calls:+--max-calls "$max_calls"} ${max_minutes:+--max-minutes "$max_minutes"} \
    ${workers:+--workers "$workers"} ${model:+--model "$model"} || status=$?
fi
python3 -I bench/office/report.py "$out"
echo "results in $out (per-shard logs in <shard>/log.txt)"
exit $status
