#!/bin/sh
# Scores web page extraction on the article-extraction-benchmark corpus.
# Usage: bench/articles.sh <article-extraction-benchmark checkout> [timed_passes]
# Set STOPHY_API to a stophy-api checkout to score its cleanpage crate on the same pages.
# Set BOOTSTRAP to change the number of bootstrap samples (default 200).
# Markdown becomes the benchmark's plain text by dropping image syntax and link destinations.
set -eu
bench=$(cd "$1" && pwd)
passes=${2:-5}
python=${PYTHON:-python3}
root=$(cd "$(dirname "$0")/.." && pwd)
work="$bench/.parser"
rm -rf "$work/html" "$work/parser" "$work/cleanpage"
mkdir -p "$work/html"
for page in "$bench"/html/*.html.gz; do
  gzip -dc "$page" > "$work/html/$(basename "$page" .gz)"
done
"$python" -I - "$bench/ground-truth.json" > "$work/urls.tsv" <<'EOF'
import json, sys
for name, item in json.load(open(sys.argv[1], encoding="utf8")).items():
    print(f"{name}\t{item.get('url', '')}")
EOF

to_output() {
  "$python" -I - "$1" "$2" "$3" <<'EOF'
import json, re, sys
from pathlib import Path
image = re.compile(r'!\[[^\]]*\]\((?:[^()\s]|\([^()]*\))*\)')
link = re.compile(r'\[((?:[^\[\]]|\[[^\[\]]*\])*)\]\((?:[^()\s]|\([^()]*\))*\)')
escape = re.compile(r'\\([!-/:-@\[-`{-~])')
def text(markdown):
    return escape.sub(r'\1', link.sub(r'\1', image.sub('', markdown)))
pages = Path(sys.argv[1])
output = {path.name.split('.')[0]: {'articleBody': text(path.read_text(encoding='utf8'))}
          for path in sorted(pages.glob('*.md'))}
Path(sys.argv[2]).write_text(json.dumps({'version': sys.argv[3], 'output': output}, ensure_ascii=False), encoding='utf8')
EOF
}

cd "$root"
printf 'parser: '
cargo run --quiet --release --locked --example pages -- "$work/html" "$work/urls.tsv" "$work/parser" "$passes"
to_output "$work/parser" "$bench/output/parser.json" "$(git rev-parse --short HEAD)"

if [ -n "${STOPHY_API:-}" ]; then
  harness="$work/cleanpage-harness"
  mkdir -p "$harness/src"
  cp "$root/bench/cleanpage.rs" "$harness/src/main.rs"
  cat > "$harness/Cargo.toml" <<EOF
[package]
name = "cleanpage-harness"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
cleanpage = { path = "$(cd "$STOPHY_API" && pwd)/crates/cleanpage" }
url = "2"
EOF
  printf 'cleanpage: '
  cargo run --quiet --release --manifest-path "$harness/Cargo.toml" -- "$work/html" "$work/urls.tsv" "$work/cleanpage" "$passes"
  to_output "$work/cleanpage" "$bench/output/cleanpage.json" "$(git -C "$STOPHY_API" rev-parse --short HEAD)"
fi

cd "$bench"
"$python" -I evaluate.py --n-bootstrap "${BOOTSTRAP:-200}"
