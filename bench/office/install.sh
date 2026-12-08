#!/bin/bash
# Installs every pinned tool of the office benchmark on Debian or Ubuntu, as root. The Dockerfile runs it; run it
# only in a container or a throwaway machine, because it installs system packages.
#   LibreOffice and pandoc from their release archives, checked against the SHA-256 in tools.json
#   the Rust toolchain $RUSTUP_TOOLCHAIN (it builds the parser too), and the anydoc crate built from its crates.io archive, checked against its SHA-256
#   every Python library in its own virtualenv under $TOOLS_DIR/venvs, resolved by uv with `--exclude-newer`, so the
#   library and all of its dependencies are releases from before the cutoff date in tools.json; unstructured also gets
#   the spaCy model it pins, which it would otherwise download on first use
# Everything goes under $TOOLS_DIR (default /opt/bench); the installed versions are listed in $TOOLS_DIR/tools.txt.
set -eux
. "$(dirname "$0")/pin.sh"
TOOLS_DIR=${TOOLS_DIR:-/opt/bench}
RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:?the Rust version, set by the Dockerfile}
verified() { echo "$2  $1" | sha256sum -c -; }

mkdir -p "$TOOLS_DIR/venvs" /tmp/install
cd /tmp/install
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl gcc libc6-dev poppler-utils python3 python3-venv \
  fonts-liberation fonts-dejavu-core libxinerama1 libxrandr2 libxrender1 libxext6 libx11-6 libx11-xcb1 libsm6 libice6 \
  libcups2t64 libdbus-glib-1-2 libcairo2 libnss3 libgl1 libfontconfig1 libxslt1.1 >/dev/null

libreoffice=$(pin tools libreoffice version)
curl --proto '=https' -sSfL -o libreoffice.tar.gz \
  "https://download.documentfoundation.org/libreoffice/stable/$libreoffice/deb/x86_64/LibreOffice_${libreoffice}_Linux_x86-64_deb.tar.gz"
verified libreoffice.tar.gz "$(pin tools libreoffice sha256)"
tar -xzf libreoffice.tar.gz
apt-get install -y -qq --no-install-recommends ./LibreOffice_*/DEBS/*.deb >/dev/null
ln -sf "/opt/libreoffice${libreoffice%.*}/program/soffice" /usr/local/bin/soffice
rm -rf LibreOffice_* libreoffice.tar.gz

pandoc=$(pin tools pandoc version)
curl --proto '=https' -sSfL -o pandoc.tar.gz "https://github.com/jgm/pandoc/releases/download/$pandoc/pandoc-$pandoc-linux-amd64.tar.gz"
verified pandoc.tar.gz "$(pin tools pandoc sha256)"
tar -xzf pandoc.tar.gz -C /usr/local --strip-components=1
rm pandoc.tar.gz

export RUSTUP_HOME=$TOOLS_DIR/rustup CARGO_HOME=$TOOLS_DIR/cargo
curl --proto '=https' -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain "$RUSTUP_TOOLCHAIN"
ln -sf "$CARGO_HOME/bin/cargo" "$CARGO_HOME/bin/rustc" /usr/local/bin/
anydoc=$(pin tools anydoc version)
curl --proto '=https' -sSfL -o anydoc.crate "https://crates.io/api/v1/crates/anydoc/$anydoc/download"
verified anydoc.crate "$(pin tools anydoc sha256)"
mkdir "$TOOLS_DIR/anydoc"
tar -xzf anydoc.crate -C "$TOOLS_DIR/anydoc" --strip-components=1
(cd "$TOOLS_DIR/anydoc" && cargo build --release --example convert)

python3 -m venv "$TOOLS_DIR/uv"
"$TOOLS_DIR/uv/bin/pip" install -q "uv==$(pin uv)"
for tool in docling markitdown unstructured kreuzberg mammoth; do
  "$TOOLS_DIR/uv/bin/uv" venv -q --python python3 "$TOOLS_DIR/venvs/$tool"
  "$TOOLS_DIR/uv/bin/uv" pip install -q --python "$TOOLS_DIR/venvs/$tool/bin/python" \
    --exclude-newer "$(pin exclude_newer)" "$(pin tools "$tool" package)==$(pin tools "$tool" version)"
done
curl --proto '=https' -sSfL -o en_core_web_sm-3.8.0-py3-none-any.whl "$(pin tools unstructured model)"
verified en_core_web_sm-3.8.0-py3-none-any.whl "$(pin tools unstructured model_sha256)"
"$TOOLS_DIR/uv/bin/uv" pip install -q --python "$TOOLS_DIR/venvs/unstructured/bin/python" ./en_core_web_sm-3.8.0-py3-none-any.whl

{
  soffice --version
  pandoc --version | head -1
  pandoc --list-input-formats | tr "\n" " "
  rustc --version
  for tool in "$TOOLS_DIR"/venvs/*; do
    echo "== $(basename "$tool")"
    "$TOOLS_DIR/uv/bin/uv" pip freeze --python "$tool/bin/python"
  done
} 2>&1 | tee "$TOOLS_DIR/tools.txt"
rm -rf /tmp/install /var/lib/apt/lists/*
