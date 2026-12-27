#!/bin/sh
# Builds the command tai from its sources with nothing but an earlier tai: no Rust, no C, no
# linker. That one builds it again, and the next one once more. The last two must be the same,
# byte for byte. The files for the other systems must not depend on who made them either.
# Use: scripts/check_from_tai.sh path/to/tai  (KEEP=file keeps the last one)
set -eu
tai=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
home=$(cd "$(dirname "$0")/.." && pwd)
keep=${KEEP:-}
case $keep in "" | /*) ;; *) keep=$PWD/$keep ;; esac
case $(uname -m) in arm64 | aarch64) cpu=arm64 ;; *) cpu=x86_64 ;; esac
[ "$(uname)" = Linux ] && cpu=linux-$cpu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/bare" "$work/tmp" "$work/home"
for n in front code run lib sys tool scripts; do [ -d "$home/$n" ] && cp -R "$home/$n" "$work/$n"; done
rm -f "$work/tool/sources.tai"
# The only program of the system that the maker runs.
ln -s "$(command -v realpath)" "$work/bare/realpath"
mkdir "$work/maker"
cp "$home"/front/*.tai "$home"/code/*.tai "$home/scripts/build_with_tai.tai" "$work/maker"
# The command has its own places.tai, so its files go over the others.
cp "$home"/front/*.tai "$home"/code/*.tai "$home"/tool/*.tai "$work/tool"
rm -f "$work/tool/sources.tai"
cp "$home/src/speak.txt" "$work/tool"
mkdir "$work/tool/studio"
cp "$home"/templates/studio/* "$home/examples/points.csv" "$work/tool/studio"
cd "$work"
# build WITH CPU OUT, with a PATH of realpath alone and no settings of this computer
build() {
    rm -f tool/sources.tai
    env -i PATH="$work/bare" HOME="$work/home" TMPDIR="$work/tmp" "$1" run maker/build_with_tai.tai -- "$work/run" "$2-tool" "$work/tool/tai.tai" "$work/$3"
    chmod +x "$3"
}
build "$tai" "$cpu" one
build ./one "$cpu" two
build ./two "$cpu" three
cmp two three
echo "tai makes itself: $(wc -c < three | tr -d ' ') bytes, the same twice"
if [ -n "$keep" ]; then cp three "$keep"; fi
