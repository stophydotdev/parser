#!/bin/bash
# Runs the office benchmark on Cloudflare and prints per-format scores and speed for the parser and anydoc.
#
#   bench/office/run.sh [--limit N] [--judge] [--budget-usd D] [--pair a,b] [--model M] [--shards S] [--job NAME] [--out DIR]
#
# --limit N      the first N documents of the manifest, taken round-robin across formats (default: all)
# --judge        also run the LLM judge. More than 5 documents needs --budget-usd, which stops the judge once spent
# --pair a,b     the tools to judge (default parser,anydoc). `anydoc,text` judges anydoc against plain pdftotext, a
#                floor that always has output; join pairs with a colon: parser,anydoc:anydoc,text
# --model M      judge model, default claude-sonnet-5-5; JUDGE_PRICE_IN and JUDGE_PRICE_OUT set its $ per million tokens
# --out DIR      where the results land (default ~/.cache/office-bench/runs/<job>)
set -euo pipefail
cd "$(dirname "$0")/../.."
limit=0 judge=0 budget= pair=parser,anydoc model=claude-sonnet-5-5 shards= job=office-$(date -u +%m%d-%H%M%S) out=
while (($#)); do
  case $1 in
    --limit) limit=$2; shift 2 ;;
    --judge) judge=1; shift ;;
    --budget-usd) budget=$2; shift 2 ;;
    --pair) pair=$2; shift 2 ;;
    --model) model=$2; shift 2 ;;
    --shards) shards=$2; shift 2 ;;
    --job) job=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
out=${out:-$HOME/.cache/office-bench/runs/$job}
[[ -e $out ]] && { echo "$out exists: results go in a new directory" >&2; exit 2; }

plan=$(mktemp -d)
trap 'rm -rf "$plan"' EXIT
grep -v '^#' bench/office/manifest.tsv | awk -F'\t' '{ n[$2]++; print n[$2] "\t" $2 "\t" $1 }' | sort -k1,1n -k2,2 | cut -f3 > "$plan/docs.txt"
if ((limit > 0)); then head -n "$limit" "$plan/docs.txt" > "$plan/limited" && mv "$plan/limited" "$plan/docs.txt"; fi
docs=$(wc -l < "$plan/docs.txt")
if ((judge && docs > 5)) && [[ -z $budget ]]; then
  echo "judging $docs documents needs --budget-usd; the judge dry run is at most 5 (--limit 5)" >&2
  exit 2
fi
shards=${shards:-$(( (docs + 9) / 10 > 8 ? 8 : (docs + 9) / 10 ))}

git ls-files -co --exclude-standard -z | tar --null -T - -czf "$plan/code.tar.gz"
cf-job put "$job" "$plan/code.tar.gz"
cf-job put "$job" "$plan/docs.txt"
status=0
cf-job run "$job" bench/office/shard.sh --shards "$shards" --size standard-4 --hours 3 --egress \
  --var "JUDGE=$judge" --var "PAIR=$pair" --var "JUDGE_MODEL=$model" ${budget:+--var "BUDGET=$budget"} || status=$?
mkdir -p "$out"
cf-job get "$job" "$out"
python3 -I bench/office/report.py "$out"
echo "results in $out (job $job; cf-job clean $job removes its R2 files)"
exit $status
