#!/bin/bash
# Installs Tai for one person, without sudo.
#   curl -fsSL https://raw.githubusercontent.com/34534-sys/Tai/main/install.sh | bash
#   bash install.sh               install or upgrade, and keep the version before
#   bash install.sh --rollback    go back to the version before
#   bash install.sh --uninstall   remove the program; projects and data stay
# TAI_BIN_DIR   folder for the program (default ~/.local/bin)
# TAI_VERSION   version to download (default: the latest stable one)
set -euo pipefail

site=${TAI_SITE:-https://github.com/34534-sys/Tai/releases}
bin=${TAI_BIN_DIR:-"$HOME/.local/bin"}
dest=$bin/tai
before=$bin/tai.previous
script=${BASH_SOURCE[0]:-}
work=''
new=''

clean() {
  [[ -z $work ]] || rm -rf "$work"
  [[ -z $new ]] || rm -f "$new"
}
trap clean EXIT
fail() {
  echo "error: $*" >&2
  exit 1
}
# Only a program that says it is Tai is replaced or removed.
is_tai() { [[ $("$1" --version 2>/dev/null) == 'Tai Core '* ]]; }
there() { [[ -e $1 || -L $1 ]]; }

system() {
  local os cpu
  os=$(uname -s)
  cpu=$(uname -m)
  # A terminal under Rosetta says x86_64 on a Mac with Apple Silicon.
  if [[ $os == Darwin && $(sysctl -n hw.optional.arm64 2>/dev/null) == 1 ]]; then cpu=arm64; fi
  case $os-$cpu in
    Darwin-arm64) echo macos-arm64 ;;
    Linux-x86_64) echo linux-x86_64 ;;
    *) fail "there is no ready-made Tai for $os $cpu. Get the source and run: cargo build --release" ;;
  esac
}

# Leaves the unpacked package in $work/package.
download() {
  local name version file
  name=$(system)
  version=${TAI_VERSION:-}
  if [[ -z $version ]]; then
    version=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$site/latest")
    version=${version##*/v}
    [[ $version == [0-9]* ]] || fail "cannot find the latest version at $site/latest"
  fi
  file=tai-$version-$name.tar.gz
  if [[ $name == macos-* ]]; then file=tai-$version-$name.zip; fi
  echo "Downloading $file"
  curl -fsSL -o "$work/$file" "$site/download/v$version/$file"
  curl -fsSL -o "$work/$file.sha256" "$site/download/v$version/$file.sha256"
  local sum=(shasum -a 256)
  if command -v sha256sum >/dev/null; then sum=(sha256sum); fi
  (cd "$work" && "${sum[@]}" -c "$file.sha256" >/dev/null 2>&1) ||
    fail "$file does not match its SHA-256. Nothing was installed"
  if [[ $file == *.zip ]]; then unzip -q "$work/$file" -d "$work"; else tar -xzf "$work/$file" -C "$work"; fi
  mv "$work/tai-$version-$name" "$work/package"
}

path_help() {
  local first profile shown=$bin
  if [[ $bin == "$HOME"/* ]]; then shown="\$HOME${bin#"$HOME"}"; fi
  first=$(command -v tai || true)
  if [[ $first == "$dest" ]]; then
    echo "Try: tai --version"
    return
  fi
  if [[ -n $first ]]; then
    echo "Another tai comes first in PATH: $first ($("$first" --version 2>/dev/null || echo 'not Tai'))"
  fi
  case ${SHELL:-}-$(uname -s) in
    */zsh-*) profile='~/.zshrc' ;;
    */bash-Darwin) profile='~/.bash_profile' ;;
    *) profile='~/.bashrc' ;;
  esac
  echo 'Run these two lines once, so that this terminal and new ones find it:'
  echo "  echo 'export PATH=\"$shown:\$PATH\"' >> $profile"
  echo "  export PATH=\"$shown:\$PATH\""
}

install() {
  local here='' from version old
  if [[ -n $script && -f $script ]]; then here=$(cd "$(dirname "$script")" && pwd); fi
  if [[ -n $here && -f $here/tai ]]; then
    from=$here/tai
  elif [[ -n $here && -f $here/Cargo.toml ]]; then
    (cd "$here" && cargo build --locked --release)
    from=$here/target/release/tai
  else
    work=$(mktemp -d)
    download
    from=$work/package/tai
  fi
  if [[ $(uname -s) == Darwin ]]; then
    codesign --verify "$from" 2>/dev/null || fail "this copy of Tai is damaged. Download it again"
    if xattr -p com.apple.quarantine "$from" >/dev/null 2>&1; then
      fail "macOS blocks this copy, because a browser downloaded it and Tai has no Apple certificate.
Use the curl command in START-TH.md. Or compare the SHA-256 of the ZIP yourself, then run
  xattr -d com.apple.quarantine $(printf %q "$from")
and this script again"
    fi
  fi
  mkdir -p "$bin"
  new=$(mktemp "$bin/.tai.XXXXXX")
  cp "$from" "$new"
  chmod 755 "$new"
  version=$("$new" --version) || fail "this copy of Tai does not run on this system"
  if there "$dest" && cmp -s "$new" "$dest"; then
    echo "$version is already installed in $bin"
    path_help
    return
  fi
  if there "$dest"; then
    is_tai "$dest" || fail "$dest is another program. Nothing was changed. Choose another folder with TAI_BIN_DIR"
    old=$("$dest" --version)
    mv -f "$dest" "$before"
    echo "Keeping $old for: bash install.sh --rollback"
  fi
  mv -f "$new" "$dest"
  echo "Installed $version in $bin"
  path_help
}

rollback() {
  if ! there "$before" || ! is_tai "$before"; then fail "there is no version before this one in $bin"; fi
  if there "$dest" && ! is_tai "$dest"; then fail "$dest is another program. Nothing was changed"; fi
  new=$(mktemp "$bin/.tai.XXXXXX")
  mv -f "$before" "$new"
  if there "$dest"; then mv -f "$dest" "$before"; fi
  mv -f "$new" "$dest"
  echo "Now using $("$dest" --version)"
}

uninstall() {
  local file found=''
  for file in "$dest" "$before"; do
    there "$file" || continue
    is_tai "$file" || fail "$file is another program. Nothing was removed"
    found=yes
  done
  [[ -n $found ]] || fail "there is no Tai in $bin"
  rm -f "$dest" "$before"
  echo "Removed Tai from $bin. Your projects and data are untouched."
}

case ${1:-} in
  '') install ;;
  --rollback) rollback ;;
  --uninstall) uninstall ;;
  *) fail "unknown option $1. Use --rollback or --uninstall" ;;
esac
