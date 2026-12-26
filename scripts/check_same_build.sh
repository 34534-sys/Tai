#!/bin/bash
# Builds the current commit twice, in folders with other names, and compares every byte before
# anything is signed. Usage: bash scripts/check_same_build.sh [SHA256 that somebody else got]
# Needs about 1 GB. TAI_JOBS limits how many parts are built at once.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/clean_build.sh
[[ -z $(git status --porcelain --untracked-files=no) ]] || { echo 'commit your changes first' >&2; exit 1; }
work=$(mktemp -d "${TMPDIR:-/tmp}/tai-same.XXXXXX")
trap 'rm -rf "$work"' EXIT
hash() { shasum -a 256 "$1" | cut -d' ' -f1; }
clean_build "$work/one" "$work/target"
mv "$work/target/release/tai" "$work/first"
rm -rf "$work/target"
clean_build "$work/a second folder" "$work/other target"
second="$work/other target/release/tai"
echo "$(hash "$work/first") first"
echo "$(hash "$second") second"
if ! cmp "$work/first" "$second"; then
  # Where they differ, to find out why.
  diff <(strings -a "$work/first") <(strings -a "$second") | head -20 >&2 || true
  exit 1
fi
if [[ $# -ge 1 && $1 != "$(hash "$second")" ]]; then echo "not the same as $1" >&2; exit 1; fi
echo "same bytes twice from commit $(git rev-parse HEAD) with $(rustc --version)"
