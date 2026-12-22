#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
cli=target/release/tai
[[ $(uname -sm) == 'Darwin arm64' ]]
name="tai-$("$cli" -V | awk '{print $3}')-macos-arm64"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
pkg="$stage/$name"
mkdir -p "$pkg" "$stage/clean" target/alpha
cp "$cli" install.sh START-TH.md LANGUAGE-TH.md main.tai "$pkg/"
cp -R examples "$pkg/"
(cd "$stage" && zip -qr "$name.zip" "$name" && unzip -q "$name.zip" -d clean)
(
  cd "$stage/clean/$name"
  export HOME="$stage/empty home" PATH=/usr/bin:/bin
  bash install.sh
  bash install.sh
  export PATH="$HOME/.local/bin:$PATH"
  cmp ./tai "$(command -v tai)"
  tai main.tai | grep 60
  tai examples/greeting.tai >greeting.txt
  grep 'สวัสดี Tai ยอดรวม 60 บาท' greeting.txt
  tai build examples/greeting.tai -o greeting
  ./greeting | cmp - greeting.txt
  sed -n '/^fn double/,/^if total/p' START-TH.md >price.tai
  [[ $(tai price.tai) == 120 ]]
  tai check price.tai
  tai build price.tai -o price
  [[ $(./price) == 120 ]]
  tai new demo --studio
  cd demo
  tai test
  tai run
)
installed="$stage/empty home/.local/bin/tai"
python3 scripts/check_studio.py "$installed" --native
"$installed" build "$stage/clean/$name/price.tai" --native --release -o "$stage/native"
[[ $("$stage/native") == 120 ]]
cp "$stage/$name.zip" target/alpha/
(cd target/alpha && shasum -a 256 "$name.zip" > "$name.zip.sha256" && shasum -a 256 -c "$name.zip.sha256")
