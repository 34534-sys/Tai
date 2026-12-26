# For other scripts: `clean_build FOLDER TARGET` clones the current commit into FOLDER and builds
# the release program in TARGET. It must not carry the folders of the person who built it, also
# so that others get the same bytes.
clean_build() {
  local commit crates index flags
  commit=$(git rev-parse HEAD)
  git clone -q --no-hardlinks . "$1"
  (
    cd "$1"
    git checkout -q "$commit"
    crates=${CARGO_HOME:-$HOME/.cargo}/registry/src
    # Between two flags is the byte that Cargo wants there, because folders may have spaces.
    flags="--remap-path-prefix=$HOME=~"$'\x1f'"--remap-path-prefix=$PWD=tai"
    for index in "$crates"/*; do flags+=$'\x1f'"--remap-path-prefix=$index=crates"; done
    export CARGO_ENCODED_RUSTFLAGS=$flags
    export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=$2
    cargo build --release --locked ${TAI_JOBS:+-j "$TAI_JOBS"}
  )
  if grep -aq "$HOME" "$2/release/tai"; then echo "the program contains $HOME" >&2; return 1; fi
}
