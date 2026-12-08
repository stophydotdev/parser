#!/bin/sh
# Scores the parser on the opendataloader-bench corpus.
# Usage: bench/score.sh <opendataloader-bench checkout> [timed_passes]
# The checkout's Python environment needs apted, beautifulsoup4, lxml and rapidfuzz.
set -eu
bench=$(cd "$1" && pwd)
passes=${2:-0}
python=${PYTHON:-python3}
cd "$(dirname "$0")/.."
cargo run --quiet --release --locked --example corpus -- "$bench/pdfs" "$bench/prediction/parser/markdown" "$passes"
(cd "$bench" && "$python" src/evaluator.py --engine parser --log-level WARNING >/dev/null)
"$python" - "$bench/prediction/parser/evaluation.json" <<'EOF'
import json, sys
metrics = json.load(open(sys.argv[1]))["metrics"]["score"]
print("overall {overall_mean:.4f}  reading order {nid_mean:.4f}  tables {teds_mean:.4f}  headings {mhs_mean:.4f}".format(**metrics))
EOF
