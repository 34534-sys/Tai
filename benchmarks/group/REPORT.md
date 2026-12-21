# Tai 0.0.19 on Apple M5 arm64

## CSV and aggregation

The 8,335,092 byte, four-column CSV from the 0.0.14 workload has 500,000
rows. Its SHA-256 is c42c91b252feb1831a9748facf3b44ebb2f2f455e388901bdff67e1112ad38ee.
Select price > 500, group by category and sort 64 groups. The harness checks
all counts, totals and averages against the generator on every run.
249,998 rows qualify and their prices sum to 187,589,362.

| Runtime | Processing ms | Wall ms | Peak RSS MiB |
| --- | ---: | ---: | ---: |
| Tai 0.0.19 native | 45.080 | 53.214 | 22.156 |
| Tai 0.0.18 native | 72.320 | 80.937 | 29.469 |
| Tai 0.0.19 run | 52.385 | 61.342 | 22.422 |
| Tai 0.0.19 native streaming | 51.210 | 59.119 | 2.484 |
| Tai 0.0.18 native streaming | 62.261 | 70.363 | 2.531 |
| Python 3.9.6 pandas 2.3.3 | 73.451 | 514.888 | 154.930 |
| Python csv streaming | 299.712 | 333.005 | 9.727 |
| R 4.6.2 base | 159.000 | 311.948 | 113.719 |

Processing includes parsing the CSV through producing the sorted aggregates,
excluding imports and printing. Wall time includes process startup, imports,
printing and /usr/bin/time -l. RSS is peak resident memory for that process.
R used its arm64 native binary with vanilla settings via a local wrapper.
The CSV contains short repeated unquoted labels. Quoted rows, high cardinality
and different type distributions can change these results substantially.

## Grouping only

Input is two integer columns with 2,000,000 rows, 127 groups. Timing covers
group_by and summarize with count, sum, mean, min, max. It excludes input
construction and output. All values and first-seen order checked against Python.

| Native executable | Median ms |
| --- | ---: |
| Tai 0.0.18 | 91.031 |
| Tai 0.0.19 set_workers(1) | 91.120 |
| Tai 0.0.19 auto | 10.740 |

Each experiment rotates order, discards a warm-up and measures 10 fresh
processes per implementation. Reported values are medians. Native builds
use --release and exclude compilation. Raw data is in raw.csv and reduce.csv.
With rustc, both Tai versions, pandas and Rscript available, run from the
unpacked directory on macOS. These commands regenerate the CSV results.

```sh
python3 benchmarks/group/compare.py ./tai /path/to/v18/tai Rscript
python3 benchmarks/group/reduce.py /path/to/v18/tai ./tai
```
