# Tai Core 0.0.9 vs Rust • Apple M5

From the source tree run `python3 benchmarks/native09/compare.py target/release/tai`.
The script checks stdout, rotates execution order and records 12 rounds after one warm-up.
summary.csv reports median wall time including process launch and /usr/bin/time -l,
median peak RSS, and executable size. Compilation is excluded. Both matrix cases
use one worker. Rust uses black_box inputs and one executable for all cases.
Tai generates a separate Rust program per case. Startup costs and compiler
optimizations limit conclusions about individual operations.
