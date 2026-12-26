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
    # Some crates write code while they are built, and its place is in their messages.
    mkdir -p "$2"
    flags+=$'\x1f'"--remap-path-prefix=$2=target"$'\x1f'"--remap-path-prefix=$(cd "$2" && pwd -P)=target"
    export CARGO_ENCODED_RUSTFLAGS=$flags
    export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=$2
    cargo build --release --locked ${TAI_JOBS:+-j "$TAI_JOBS"}
  )
  local place
  for place in "$HOME" "$1" "$2"; do
    if grep -aqF "$place" "$2/release/tai"; then echo "the program contains $place" >&2; return 1; fi
  done
}
