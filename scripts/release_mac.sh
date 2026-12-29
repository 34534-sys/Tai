#!/bin/bash
# Builds the macOS package from a clean copy of the current commit, then installs and tries it.
# The package has the command without Rust. The Rust core only makes the first maker.
# Usage: bash scripts/release_mac.sh OUT [PATH_OF_AN_OLDER_TAI...]
# Publishes nothing. TAI_TARGET keeps the build elsewhere than in the clean copy.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/clean_build.sh
[[ $# -ge 1 ]] || { sed -n 2,5p "$0"; exit 2; }
[[ "$(uname -s)-$(uname -m)" == Darwin-arm64 ]] || { echo 'needs a Mac with Apple Silicon' >&2; exit 1; }
[[ -z $(git status --porcelain --untracked-files=no) ]] || { echo 'commit your changes first' >&2; exit 1; }
mkdir -p "$1"
out=$(cd "$1" && pwd)
shift
olds=()
for old in "$@"; do olds+=("$(cd "$(dirname "$old")" && pwd)/$(basename "$old")"); done
commit=$(git rev-parse HEAD)
work=$(mktemp -d "${TMPDIR:-/tmp}/tai-release.XXXXXX")
trap 'rm -rf "$work"' EXIT
target=${TAI_TARGET:-$work/target}
clean_build "$work/tai" "$target"
cd "$work/tai"
tai=$work/tai-own
python3 scripts/make_tool.py "$target/release/tai" "$tai"
python3 scripts/notices.py --check
python3 scripts/check_compat.py "$tai"
python3 scripts/package.py "$tai" "$out"
# An empty array is an error for the bash of macOS under set -u.
for old in ${olds[@]+"${olds[@]}"}; do
  # The package comes out the same, only the trial begins with the older one.
  python3 scripts/package.py "$tai" "$out" --old "$old"
  python3 scripts/check_upgrade.py "$old" "$tai"
done
python3 scripts/sbom.py "$tai" --own > "$out/tai.spdx.json"
echo "built from commit $commit"
