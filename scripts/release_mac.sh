#!/bin/bash
# Builds the macOS package from a clean copy of the current commit, then installs and tries it.
# Usage: bash scripts/release_mac.sh OUT [PATH_OF_AN_OLDER_TAI]
# Publishes nothing. TAI_TARGET keeps the build elsewhere than in the clean copy.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $# -ge 1 ]] || { sed -n 2,4p "$0"; exit 2; }
[[ "$(uname -s)-$(uname -m)" == Darwin-arm64 ]] || { echo 'needs a Mac with Apple Silicon' >&2; exit 1; }
[[ -z $(git status --porcelain --untracked-files=no) ]] || { echo 'commit your changes first' >&2; exit 1; }
mkdir -p "$1"
out=$(cd "$1" && pwd)
old=${2:+$(cd "$(dirname "$2")" && pwd)/$(basename "$2")}
commit=$(git rev-parse HEAD)
work=$(mktemp -d "${TMPDIR:-/tmp}/tai-release.XXXXXX")
trap 'rm -rf "$work"' EXIT
git clone -q --no-hardlinks . "$work/tai"
cd "$work/tai"
git checkout -q "$commit"
# The program must not carry the folders of the person who built it.
crates=${CARGO_HOME:-$HOME/.cargo}/registry/src
export RUSTFLAGS="--remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=tai"
for index in "$crates"/*; do RUSTFLAGS+=" --remap-path-prefix=$index=crates"; done
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=${TAI_TARGET:-$work/target}
cargo build --release --locked
tai=$CARGO_TARGET_DIR/release/tai
if grep -aq "$HOME" "$tai"; then echo "the program contains $HOME" >&2; exit 1; fi
python3 scripts/notices.py --check
python3 scripts/check_embed.py "$tai"
if [[ -n $old ]]; then
  python3 scripts/package.py "$tai" "$out" --old "$old"
  python3 scripts/check_upgrade.py "$old" "$tai"
else
  python3 scripts/package.py "$tai" "$out"
fi
echo "built from commit $commit"
