#!/bin/bash
# One shard of an office benchmark run on Cloudflare: started by run.sh through `cf-job run`.
# Builds the parser example from jobs/$JOB/in/code.tar.gz and the pinned anydoc crate, downloads this shard's
# documents (every shard-th line of docs.txt), renders their first pages with LibreOffice, converts and times
# both tools, and with V_JUDGE=1 runs the judge. Results go to jobs/$JOB/out/$SHARD/results/.
# No `pipefail` on purpose: a grep that finds nothing would end the shard silently.
set -eux
ANYDOC_VERSION=0.2.5
ANYDOC_SHA256=ae154cb7eea57f6844f090210f08b3609daf6bceea680daab472c54eb8a9bf56
in=r2:stophy-cf-job/jobs/$JOB/in
saved=r2:stophy-cf-job/jobs/$JOB/out/$SHARD
mkdir -p /work/repo /work/results /work/docs /work/truth
cd /work
echo "== box"; nproc; grep -m1 'model name' /proc/cpuinfo || true
rclone copyto "$in/code.tar.gz" code.tar.gz
rclone copyto "$in/docs.txt" docs.txt
rclone copy "$saved/results" /work/results || true
tar -xzf code.tar.gz -C repo
ids=$(awk -v s="$SHARD" -v n="$SHARDS" '(NR - 1) % n == s' docs.txt)
echo "== documents: $ids"
trap 'rclone copy /work/results "$saved/results"; rclone copy /work/out "$saved/out" --include "*.md"' EXIT

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends gcc libc6-dev poppler-utils fonts-liberation fonts-dejavu-core \
  libreoffice-core libreoffice-writer libreoffice-calc libreoffice-impress >/dev/null
curl --proto '=https' -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain 1.100.1
. "$HOME/.cargo/env"

(cd repo && cargo build --release --locked --example convert)
curl --proto '=https' -sSfL -o anydoc.crate "https://crates.io/api/v1/crates/anydoc/$ANYDOC_VERSION/download"
echo "$ANYDOC_SHA256  anydoc.crate" | sha256sum -c -
mkdir anydoc && tar -xzf anydoc.crate -C anydoc --strip-components=1
(cd anydoc && cargo build --release --example convert)
anydoc/target/release/examples/convert --help 2>&1 | head -3 || true

python3 -I repo/bench/office/corpus.py fetch /work/docs $ids || true

for id in $ids; do
  doc=$(ls docs/$id.* 2>/dev/null | head -1)
  [ -n "$doc" ] || { echo "$id: not downloaded"; continue; }
  mkdir -p pdf "truth/$id" out/text
  timeout 240 soffice -env:UserInstallation=file:///tmp/lo-profile --headless --convert-to pdf --outdir pdf "$doc" || echo "$id: soffice failed"
  if [ -f "pdf/$id.pdf" ]; then
    pdftoppm -r 100 -f 1 -l 6 -png "pdf/$id.pdf" "truth/$id/page" || true
    pdftotext "pdf/$id.pdf" "out/text/$id.md" || true
  fi
done

PARSER_BIN=/work/repo/target/release/examples/convert ANYDOC_BIN=/work/anydoc/target/release/examples/convert \
  python3 -I repo/bench/office/convert.py docs /work $ids

if [ "${V_JUDGE:-0}" = 1 ]; then
  for pair in ${V_PAIR//:/ }; do
    python3 -I repo/bench/office/judge.py /work "$pair" $ids --model "$V_JUDGE_MODEL" ${V_BUDGET:+--budget-usd "$V_BUDGET"}
  done
fi
