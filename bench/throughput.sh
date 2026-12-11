#!/bin/sh
# Measures web page throughput on the article-extraction-benchmark corpus.
# Usage: bench/throughput.sh <article-extraction-benchmark checkout> [threads] [rounds]
# Reports allocations and bytes per page, failing when allocations per page rise more than
# 10% over bench/allocations-budget; then pages/s and peak RSS on <threads> threads
# (default: every core); then, when `perf` is on PATH, user-space instructions per page.
set -eu
bench=$(cd "$1" && pwd)
threads=${2:-$(nproc)}
rounds=${3:-3}
root=$(cd "$(dirname "$0")/.." && pwd)
work="$bench/.parser"
rm -rf "$work/html"
mkdir -p "$work/html"
for page in "$bench"/html/*.html.gz; do
  gzip -dc "$page" > "$work/html/$(basename "$page" .gz)"
done
python3 -I - "$bench/ground-truth.json" > "$work/urls.tsv" <<'EOF'
import json, sys
for name, item in json.load(open(sys.argv[1], encoding="utf8")).items():
    print(f"{name}\t{item.get('url', '')}")
EOF

cd "$root"
cargo build --quiet --release --locked --example throughput
binary="${CARGO_TARGET_DIR:-$root/target}/release/examples/throughput"
"$binary" "$work/html" "$work/urls.tsv" --allocations --budget "$(cat bench/allocations-budget)" \
  --threads "$threads" --rounds "$rounds"

if command -v perf > /dev/null; then
  instructions() {
    perf stat -x, -e instructions:u "$binary" "$work/html" "$work/urls.tsv" --threads 1 --rounds "$1" \
      2>&1 > /dev/null | awk -F, '/instructions/ { print $1 }'
  }
  pages=$(ls "$work/html" | wc -l)
  loaded=$(instructions 0)
  parsed=$(instructions "$rounds")
  echo "instructions per page $(( (parsed - loaded) / (pages * rounds) ))"
fi
