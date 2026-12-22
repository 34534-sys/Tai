#!/bin/bash
# Local development helper. Never installs the compiler or updates benchmark data.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-quick}" in
  doctor)
    uname -sm
    rustc --version
    cargo --version
    python3 --version
    if [[ "$(uname -s)" == Darwin ]]; then
      xcrun --find clang
      xcrun --show-sdk-path
    fi
    if command -v tai >/dev/null; then
      printf 'Installed CLI  '
      tai -V
    fi
    if [[ -x ./target/release/tai ]]; then
      printf 'Local release  '
      ./target/release/tai -V
    fi
    if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
      git status --short --branch
    else
      echo 'No Git history in this directory. Save a source snapshot before changes.'
    fi
    ;;
  quick)
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked --bin tai
    cargo build --locked
    ./target/debug/tai check examples/dashboard.tai
    ./target/debug/tai run examples/fibonacci.tai
    ;;
  test)
    cargo test --locked
    cargo build --locked --release
    if [[ "$(uname -s)" == Darwin ]]; then python3 scripts/check_ui.py ./target/release/tai; fi
    python3 scripts/check_packages.py ./target/release/tai
    python3 scripts/check_studio.py ./target/release/tai --native
    python3 scripts/check_sqlite.py ./target/release/tai
    python3 scripts/check_web.py ./target/release/tai
    python3 scripts/check_html.py ./target/release/tai
    ;;
  preview)
    bash scripts/preview.sh
    ;;
  *)
    echo 'Usage: bash scripts/dev.sh [doctor|quick|test|preview]' >&2
    exit 2
    ;;
esac
