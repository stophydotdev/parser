#!/bin/bash
# One shard of an office benchmark run, inside the image (run.sh starts it): downloads the documents named by its
# arguments, renders their first pages with LibreOffice, and converts and times every tool in $TOOLS. Everything it writes
# goes to $OUT (default /out): results/, the Markdown in out/, and the rendered pages in truth/ that judge.py reads.
#
#   TOOLS=parser,pandoc shard.sh docx-001 odt-003 ...
#
# No `pipefail` on purpose: a grep that finds nothing would end the shard silently.
set -eux
TOOLS_DIR=${TOOLS_DIR:-/opt/bench}
REPO=${REPO:-/bench/repo}
OUT=${OUT:-/out}
SCRATCH=$(mktemp -d)
ids=$*
mkdir -p "$OUT/results" "$OUT/truth" "$OUT/out/text" "$SCRATCH/docs" "$SCRATCH/pdf"
echo "== box"; nproc; grep -m1 'model name' /proc/cpuinfo || true
echo "== documents: $ids"
cp "$TOOLS_DIR/tools.txt" "$OUT/results/tools.txt"

python3 -I "$REPO/bench/office/corpus.py" fetch "$SCRATCH/docs" $ids || true

for id in $ids; do
  doc=$(ls "$SCRATCH/docs/$id".* 2>/dev/null | head -1)
  [ -n "$doc" ] || { echo "$id: not downloaded"; continue; }
  mkdir -p "$OUT/truth/$id"
  timeout 240 soffice -env:UserInstallation=file:///tmp/lo-profile --headless --convert-to pdf --outdir "$SCRATCH/pdf" "$doc" || echo "$id: soffice failed"
  if [ -f "$SCRATCH/pdf/$id.pdf" ]; then
    pdftoppm -r 100 -f 1 -l 6 -png "$SCRATCH/pdf/$id.pdf" "$OUT/truth/$id/page" || true
    pdftotext "$SCRATCH/pdf/$id.pdf" "$OUT/out/text/$id.md" || true
  fi
done

VENVS=$TOOLS_DIR/venvs PARSER_BIN=$REPO/target/release/examples/convert ANYDOC_BIN=$TOOLS_DIR/anydoc/target/release/examples/convert \
  python3 -I "$REPO/bench/office/convert.py" "$SCRATCH/docs" "$OUT" $ids
