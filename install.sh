#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
[[ $(uname -sm) == "Darwin arm64" ]] || { echo 'Requires Apple Silicon macOS' >&2; exit 1; }
if [[ -f Cargo.toml ]]; then
  cargo build --locked --release
  src=target/release/tai
else
  src=./tai
fi
codesign --verify "$src"
bin=${TAI_BIN_DIR:-"$HOME/.local/bin"}
mkdir -p "$bin"
dest="$bin/tai"
if [[ -e "$dest" || -L "$dest" ]]; then
  cmp -s "$src" "$dest" || { echo "Already exists: $dest. Choose another TAI_BIN_DIR." >&2; exit 1; }
else
  tmp=$(mktemp "$bin/.tai.XXXXXX")
  trap 'rm -f "$tmp"' EXIT
  cp "$src" "$tmp"
  chmod 755 "$tmp"
  "$tmp" --version
  ln "$tmp" "$dest"
fi
printf 'Installed %s\nTo use in this terminal:\nexport PATH=%q:"$PATH"\ntai --version\n' "$dest" "$bin"
