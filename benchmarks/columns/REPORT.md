# Tai 0.0.18 column benchmark

Apple M5 arm64, macOS. Each process constructs two identical integer columns of
2,000,000 rows with values 0..999 repeated. The timed region multiplies the
columns, adds 7, divides by 2.0 and filters on price >= 500. Each program
checks the retained row count and sums outside that region via the harness.
Expected count 1,000,000. Net sum 582,590,500,000. Rate sum 291,295,250,000.
The timed region ends before Tai materializes selected columns for the sums.
Tai uses a row-index view, pandas and R create a filtered data frame.
Inputs in Tai share the same backing array. The pandas source requests
copy=False. Storage choices and integer widths differ between runtimes.

| Native Tai or comparison | Compute ms | Whole process ms | Peak RSS MiB |
| --- | ---: | ---: | ---: |
| Tai 0.0.17 | 80.226 | 97.426 | 80.391 |
| Tai 0.0.18 single worker | 12.544 | 28.151 | 78.641 |
| Tai 0.0.18 auto | 7.129 | 22.478 | 78.727 |
| Python 3.9.6 pandas 2.3.3 | 39.944 | 495.094 | 205.328 |
| R 4.6.2 base | 79.000 | 244.956 | 161.578 |

Medians of 10 independent processes after one warm-up per implementation.
Order rotates every round. Compilation excluded. Worker selection affects
the measured pipeline only. Wall includes setup, imports, output, validation
sums and /usr/bin/time -l. RSS covers the full process. R used the signed
arm64 distribution via a local wrapper around R --vanilla --slave.
These results describe this workload only. Run on macOS with Python, pandas,
NumPy, rustc, both Tai executables and optionally Rscript. The command
rewrites raw.csv.

```sh
python3 benchmarks/columns/compare.py /path/to/v17/tai ./tai Rscript
```

The csv subdirectory contains a separate end-to-end CSV workload with
500,000 rows using the same generator as the 0.0.14 report. It checks all
64 groups including counts, totals and averages. Its timing includes CSV
parsing and grouping. See csv/summary.csv and csv/raw.csv.
