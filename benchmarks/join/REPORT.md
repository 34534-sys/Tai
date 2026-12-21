# Tai 0.0.16 join benchmark on Apple M5, macOS arm64

500,000 sales rows are left-joined with 10,500 dimension rows on two Int
columns, store and market. The right side has 10,000 distinct key pairs
and 500 duplicate matches. 45,432 unmatched sales rows receive the region
Unknown. The join produces 522,729 rows, then groups by region, sums price,
counts rows and sorts the 65 groups. All programs read the input files.
An independent Python dictionary implementation checks every group.

| Mode | Median processing ms | Median peak RSS MiB |
| --- | ---: | ---: |
| Tai native scan_csv | 89.732 | 4.281 |
| Tai native read_csv | 95.737 | 59.672 |
| Tai run scan_csv | 92.971 | 4.500 |
| Python 3.9.6 pandas 2.3.3 | 107.868 | 192.578 |

Timers start after process launch and imports, before reading CSV, and
stop before printing. Compilation and file generation are excluded.
Peak RSS is measured by /usr/bin/time -l over the whole process and includes
runtime and libraries. Order rotates for eight samples after one warm-up.
Tai scan_csv processes the left side in batches and indexes the right table
once. Pandas merge and Tai read_csv materialize the full join. The result
is specific to this data, algorithm and hardware. A large dimension table,
many repeated matches or many groups can substantially change the cost.

On macOS with Python 3, pandas and rustc, run
`python3 benchmarks/join/compare.py ./tai` from the extracted ZIP.
The script replaces raw.csv and summary.csv.
