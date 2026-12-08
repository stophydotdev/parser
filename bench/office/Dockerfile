# The office benchmark image: pinned LibreOffice, Rust, pandoc, anydoc and Python libraries, and the parser example.
# Build from the repository root (run.sh does): docker build -f bench/office/Dockerfile -t parser-office-bench .
FROM ubuntu:noble-20261110@sha256:73b999393d07f2bf65a40373778a44dc9a6d54ad7718d29247d8ff9413c4d6a8

ENV TOOLS_DIR=/opt/bench REPO=/bench/repo RUSTUP_HOME=/opt/bench/rustup CARGO_HOME=/opt/bench/cargo RUSTUP_TOOLCHAIN=1.100.0

COPY bench/office/install.sh bench/office/pin.sh bench/office/tools.json /bench/office/
RUN /bench/office/install.sh

COPY . /bench/repo
RUN cd /bench/repo && cargo build --release --locked --example convert

ENTRYPOINT ["/bench/repo/bench/office/shard.sh"]
