#!/bin/sh
# Compares PDF reading with pdftotext on public PDFs: words, word order, table rows,
# time and peak memory.
# Usage: bench/pdf.sh <download folder> [tune|held] [runs] [name=binary]...
# Fix problems found on `tune` only, and report `held` apart. Pass the `convert` example of
# another version as name=binary to compare it. Needs curl, python3 and pdftotext.
set -eu
mkdir -p "$1"
folder=$(cd "$1" && pwd)
set_name=${2:-tune}
runs=${3:-3}
if [ $# -gt 3 ]; then shift 3; else shift $#; fi
cd "$(dirname "$0")/.."
manifest="bench/pdf/$set_name.tsv"
mkdir -p "$folder/$set_name"
while IFS="$(printf '\t')" read -r name url; do
  file="$folder/$set_name/$name.pdf"
  [ -s "$file" ] || curl -sSfL --retry 3 -A "Mozilla/5.0" -o "$file" "$url"
done < "$manifest"
cargo build --quiet --release --locked --example convert
python3 -I bench/pdf/compare.py "$folder/$set_name" "$manifest" "$runs" "$@" \
  "this=${CARGO_TARGET_DIR:-target}/release/examples/convert"
