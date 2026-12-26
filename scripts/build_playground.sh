#!/bin/sh
# Builds the page to try Tai in, into target/playground. It is for this computer only: nothing is
# sent anywhere. Look at it with `python3 -m http.server -d target/playground 8123 --bind 127.0.0.1`.
set -eu
cd "$(dirname "$0")/.."
out=${1:-target/playground}
# A program may use 1 GB, so one without end does not take all memory of the computer.
# Few warnings are about the page: it leaves out much that other systems use.
RUSTFLAGS="-A warnings -C link-arg=-zstack-size=16777216 -C link-arg=--max-memory=1073741824" CARGO_PROFILE_RELEASE_OPT_LEVEL=${OPT:-s} \
    cargo build --release --target wasm32-unknown-unknown
mkdir -p "$out"
cp playground/index.html playground/page.js playground/worker.js playground/tai.js "$out/"
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/tai.wasm" "$out/"
size=$(gzip -9 -c "$out/tai.wasm" | wc -c)
echo "$out: tai.wasm is $((size / 1024)) KB compressed"
# The page must open quickly.
[ "$size" -le 2000000 ]
