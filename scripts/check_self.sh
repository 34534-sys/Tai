#!/bin/sh
# The maker written in Tai makes itself: TAI makes the first one, which makes the second,
# which makes the third. The last two must be the same, byte for byte.
# Use: scripts/check_self.sh path/to/tai  (KEEP=file keeps the third)
set -eu
tai=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
home=$(cd "$(dirname "$0")/.." && pwd)
keep=${KEEP:-}
case $keep in "" | /*) ;; *) keep=$PWD/$keep ;; esac
case $(uname -m) in arm64 | aarch64) cpu=arm64 ;; *) cpu=x86_64 ;; esac
[ "$(uname)" = Linux ] && cpu=linux-$cpu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$home"/front/*.tai "$home"/code/*.tai "$work"
cp "$home/scripts/build_with_tai.tai" "$work/maker.tai"
cd "$work"
TAI_JIT=always "$tai" run maker.tai "$home/run" $cpu maker.tai first
for step in "first second" "second third"; do
    set -- $step
    chmod +x "$1"
    ./"$1" "$home/run" $cpu maker.tai "$2"
done
cmp second third
if [ -n "$keep" ]; then cp third "$keep" && chmod +x "$keep"; fi
echo "the maker makes itself: $(wc -c < third | tr -d ' ') bytes, the same twice"
