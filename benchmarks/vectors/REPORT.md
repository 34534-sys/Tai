# Tai 0.0.12 • Apple M5 • macOS arm64

One worker builds two million Int values, adds the vector to itself into
Float64 storage and computes both sums and a dot product. Every program
must print 2000000 99000000 198000000 26268000000. Rust uses Vec<i64>
and Vec<f64>. Each release binary was compiled separately before timing.
The Python runner rotates the programs after each round, discards one
warm-up per program and reports medians over 10 runs. Wall time includes
process startup and /usr/bin/time -l. Peak resident sizes are in MiB.

| Program | ms | Peak MiB |
| --- | ---: | ---: |
| Tai 0.0.11 run | 70.588 | 80.375 |
| Tai 0.0.12 run | 29.980 | 32.469 |
| Tai 0.0.11 native | 41.197 | 80.047 |
| Tai 0.0.12 native | 17.524 | 32.125 |
| Rust | 17.228 | 32.078 |

Use `python3 benchmarks/vectors/compare.py /path/to/old/tai ./tai` in
the extracted zip to replace raw.csv and summary.csv. Omit the old binary
to measure only this version against Rust. These results describe this
numeric workload and do not estimate general application performance.
