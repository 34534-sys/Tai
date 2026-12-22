#!/bin/bash
# Run from project root. Package only the local macOS ARM64 preview.
set -euo pipefail
[[ "$(uname -s)-$(uname -m)" == Darwin-arm64 ]]
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo test --locked --release -q
cargo build --release --locked
python3 scripts/data_check.py target/release/tai
python3 scripts/check_join.py target/release/tai
python3 scripts/check_columns.py target/release/tai
python3 scripts/check_group.py target/release/tai
python3 benchmarks/views/check.py target/release/tai
python3 scripts/check_tensor.py target/release/tai
python3 scripts/check_metal.py target/release/tai
python3 scripts/check_autograd.py target/release/tai
python3 scripts/check_network.py target/release/tai
python3 scripts/check_lsp.py target/release/tai
version=$(target/release/tai -V | awk '{print $3}')
name="tai-$version-macos-arm64"
base=$(cd "${TAI_PREVIEW_DIR:-..}" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
pkg="$stage/$name"
mkdir -p "$pkg"/{benchmarks,editors/vscode}
cp target/release/tai README.md START-TH.md install.sh main.tai "$pkg/"
cp -R examples "$pkg/"
cp benchmarks/tai_build.py benchmarks/*.tai "$pkg/benchmarks/"
cp -R benchmarks/memory benchmarks/ir benchmarks/csv benchmarks/parallel benchmarks/build benchmarks/native09 benchmarks/calls benchmarks/inference benchmarks/vectors benchmarks/stats benchmarks/dataframe benchmarks/stream benchmarks/join benchmarks/columns benchmarks/group benchmarks/tensor benchmarks/autograd benchmarks/network benchmarks/metal benchmarks/web benchmarks/html benchmarks/sqlite benchmarks/ui benchmarks/packages benchmarks/compiler benchmarks/views benchmarks/training "$pkg/benchmarks/"
mkdir -p "$pkg/benchmarks/rust"
cp benchmarks/rust/*.rs "$pkg/benchmarks/rust/"
mkdir -p "$pkg/scripts"
cp scripts/check_studio.py scripts/check_autograd.py scripts/check_metal.py scripts/check_network.py scripts/check_packages.py scripts/check_ui.py scripts/check_sqlite.py scripts/check_web.py scripts/check_html.py "$pkg/scripts/"
cp editors/vscode/tai.vsix "$pkg/editors/vscode/"
(
 cd "$stage"
 zip -qr "$name.zip" "$name"
 unzip -q "$name.zip" -d unpack
 cd "unpack/$name"
 codesign --verify ./tai
 python3 scripts/check_packages.py ./tai
 python3 scripts/check_studio.py ./tai --native
 python3 scripts/check_ui.py ./tai
 python3 scripts/check_sqlite.py ./tai
 python3 scripts/check_web.py ./tai
 python3 scripts/check_html.py ./tai
 cli="$PWD/tai"
 ./tai new numbers --lib
 ./tai new demo
 (
   cd demo
   "$cli" add ../numbers
   "$cli" list
   printf 'import numbers\nassert_eq(numbers_double(5),10)\n' > tests/test_numbers.tai
   "$cli" test
   "$cli" run > expected
   check_demo() {
     local exe=$1
     shift
     "$cli" build "$@"
     "$cli" build "$@" | grep '^fresh '
     env -i "$exe" > actual
     cmp expected actual
   }
   check_demo ./build/debug/demo
   check_demo ./build/release/demo --native --release
 )
 ./tai run examples/classify.tai cli.taim | grep 'Held-out accuracy 1'
 ./tai build examples/classify.tai --native --release -o classify
 env -i ./classify native.taim | grep 'Held-out accuracy 1'
 cmp cli.taim native.taim
 ./tai run examples/infer_model.tai native.taim > expected
 ./tai build examples/infer_model.tai --native --release -o infer_model
 env -i ./infer_model cli.taim > actual
 cmp expected actual
 ./tai run examples/dataframe.tai examples/sales.csv > expected
 ./tai build examples/dataframe.tai --native --release -o sales
 env -i ./sales examples/sales.csv > actual
 cmp expected actual
 ./tai run examples/stream.tai examples/sales.csv > streaming
 cmp expected streaming
 ./tai build examples/stream.tai --native --release -o stream
 env -i ./stream examples/sales.csv > streaming
 cmp expected streaming
 ./tai check benchmarks/stream/sales.tai
 ./tai check benchmarks/join/sales.tai
 grep '^รวม 420$' actual
 ./tai check benchmarks/dataframe/sales.tai
 ./tai run examples/stats.tai examples/samples.csv > expected
 ./tai build examples/stats.tai --native --release -o stats
 env -i ./stats examples/samples.csv > actual
 cmp expected actual
 grep '^prediction 10.94$' actual
 ./tai run benchmarks/stats/check.tai > expected
 ./tai build benchmarks/stats/check.tai --native --release -o checkstats
 env -i ./checkstats > actual
 cmp expected actual
 python3 - <<'PYTHON'
a = list(map(float,open('actual').read().split()))
b = list(map(float,open('benchmarks/stats/reference.txt').read().split()))
assert len(a)==len(b)==25 and all(abs(x-y)<1e-12 for x,y in zip(a,b))
PYTHON
 ./tai run examples/train_csv.tai examples/samples.csv interp.json
 ./tai build examples/train_csv.tai --native --release -o train
 ./tai build examples/predict.tai --native --release -o predict
 env -i ./train examples/samples.csv native.json
 cmp interp.json native.json
 ./tai run examples/predict.tai native.json 5 > expected
 env -i ./predict interp.json 5 > actual
 cmp expected actual
 python3 -c 'assert abs(float(open("actual").read())-10.94)<1e-10' 
 for file in main.tai examples/*.tai benchmarks/*.tai benchmarks/memory/*.tai benchmarks/ir/*.tai benchmarks/csv/*.tai benchmarks/parallel/*.tai; do
   ./tai check "$file"
 done
 for file in examples/train_device.tai examples/sqlite.tai examples/metal.tai examples/network.tai examples/xor.tai examples/autograd.tai examples/tensor.tai examples/pricing.tai examples/join.tai examples/students.tai benchmarks/vectors/vector.tai examples/infer.tai examples/short.tai examples/parallel.tai examples/background.tai examples/shop.tai examples/collections.tai examples/regression.tai benchmarks/*.tai benchmarks/ir/*.tai; do
   app="./test-$(basename "$file" .tai)"
   ./tai run "$file" >expected
   ./tai build "$file" --native --release -o "$app"
   env -i "$app" >actual
   cmp expected actual
 done
)
cp "$stage/$name.zip" "$base/"
(cd "$base"; shasum -a 256 "$name.zip" > "$name.zip.sha256"; shasum -a 256 -c "$name.zip.sha256")
