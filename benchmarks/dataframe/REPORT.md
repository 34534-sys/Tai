# Tai 0.0.14 DataFrame benchmark

Apple M5 arm64, macOS 26.6.2. R 4.6.2 for arm64 from the signed CRAN
distribution was run locally with vanilla settings via its native R binary.
Python 3.9.6 used pandas 2.3.3 or the standard csv module. Tai used run
and a standalone release binary. No compilation or dataset generation was timed.

| Implementation | Read + process (ms) | End to end (ms) | Peak RSS (MiB) |
| --- | ---: | ---: | ---: |
| Tai native | 67.249 | 76.206 | 29.266 |
| Tai run | 68.583 | 78.447 | 29.578 |
| Python pandas | 73.787 | 506.164 | 154.898 |
| R base | 165.500 | 319.913 | 113.805 |
| Python csv streaming | 298.925 | 333.038 | 9.719 |

All programs read the same 500,000-row, four-column CSV (8,335,092 bytes).
They retain price > 500, compute sum, count and mean by category and sort
the 64 groups. The harness verifies every group in every run against totals
calculated when generating the file. 249,998 rows matched, sum 187,589,362.
The SHA-256 of the generated input is
`c42c91b252feb1831a9748facf3b44ebb2f2f455e388901bdff67e1112ad38ee`.

Processing timers start after loading libraries and stop before printing.
Wall time includes process startup, library imports, printing and the
/usr/bin/time -l wrapper. Memory is the median process peak resident size,
including runtime and libraries. Each implementation ran once for warmup
then 10 times in rotating order, on a warm filesystem cache. Values are
medians of independent measurements. Base R uses read.csv with explicit
types and rowsum. Python csv reads one row at a time, keeping only the
group results. The other programs materialize column data. This is one
unquoted dataset, not a general language ranking. Timings may vary.

Run from an extracted archive on macOS with Python, pandas, Rscript and rustc.
The runner writes raw.csv and summary.csv in this folder.

```sh
python3 benchmarks/dataframe/compare.py ./tai
```

An optional second argument supplies an alternate Rscript path.
