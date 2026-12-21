#!/bin/bash
# Type-check Tai for Linux and Windows from any host, without a cross C toolchain.
# The bundled SQLite C build is replaced by no-op tools; nothing is linked or run.
# Real builds and tests on those systems run in CI (.github/workflows/ci.yml).
set -euo pipefail
cd "$(dirname "$0")/.."
stub=$(mktemp -d)
trap 'rm -rf "$stub"' EXIT
cat > "$stub/cc" <<'SH'
#!/bin/sh
out=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift ;;
    -o*) out="${1#-o}" ;;
    -Fo*|/Fo*) out="${1#?Fo}" ;;
  esac
  shift
done
[ -n "$out" ] && : > "$out"
exit 0
SH
cat > "$stub/ar" <<'SH'
#!/bin/sh
for a in "$@"; do case "$a" in -out:*|/OUT:*|/out:*) : > "${a#*:}"; exit 0 ;; *.a|*.lib) : > "$a"; exit 0 ;; esac; done
exit 0
SH
chmod +x "$stub/cc" "$stub/ar"
for target in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc; do
  echo "== $target"
  var=$(echo "$target" | tr '-' '_')
  env "CC_$var=$stub/cc" "AR_$var=$stub/ar" "CFLAGS_$var=" \
    cargo check --locked --all-targets --target "$target" "$@"
done
