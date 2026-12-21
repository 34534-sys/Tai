# Tai Core 0.0.9 • Apple M5 macOS arm64

Run `python3 benchmarks/build/compare.py ./tai` from the extracted archive to replace raw.csv.
After one warm-up pair, seven pairs measured wall time including CLI startup for
`tai build --release` on the generated demo. Each pair changed the library constant,
built, then repeated with unchanged source. The script verified the binary after each
build outside the timed interval. Median with edits was 454.91 ms and median with
unchanged inputs was 47.39 ms. This measures build reuse only, excluding runtime.
