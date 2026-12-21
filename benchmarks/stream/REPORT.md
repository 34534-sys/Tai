# Tai Core 0.0.15 on Apple M5, macOS ARM64

The input has four columns and 64 categories. Each run reads the CSV,
selects category and price, filters prices above 500, computes group sum,
count and mean, and sorts the result. The first two lines of each size
compare native release executables. The third runs the streaming program
through the interpreter.

| Rows | Mode | Median processing ms | Median peak RSS MiB |
| ---: | --- | ---: | ---: |
| 50,000 | read_csv | 7.801 | 5.000 |
| 50,000 | scan_csv | 6.731 | 2.375 |
| 50,000 | scan_csv run | 7.011 | 2.578 |
| 500,000 | read_csv | 73.438 | 29.297 |
| 500,000 | scan_csv | 62.740 | 2.484 |
| 500,000 | scan_csv run | 65.872 | 2.648 |
| 5,000,000 | read_csv | 737.991 | 274.797 |
| 5,000,000 | scan_csv | 623.365 | 2.484 |
| 5,000,000 | scan_csv run | 646.703 | 2.656 |

The runner checks every group against independently computed results,
rotates order and records six rounds after one warm-up per size and mode.
Timers inside the programs exclude compilation, process startup and output.
The process peak comes from /usr/bin/time -l. The streaming plan projects
out two columns before conversion. Memory depends on record size, batch
width, and group count. The results do not imply constant space for
arbitrarily many groups. The largest input was smaller than physical RAM.

To rerun on macOS with rustc and Python 3, use
`python3 benchmarks/stream/compare.py ./tai` from the extracted ZIP.
This replaces raw.csv and summary.csv. The larger case needs about 90 MB
of temporary disk space and about 275 MiB of RAM for the eager program.
