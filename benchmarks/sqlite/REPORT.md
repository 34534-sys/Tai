# Tai 0.0.26 SQLite on Apple M5

| System | Insert ms | Read + sum ms | Process wall ms | Peak RSS MiB |
|---|---:|---:|---:|---:|
| Tai Native | 19.835 | 2.628 | 39.085 | 8.477 |
| Tai run | 19.795 | 2.677 | 46.500 | 8.859 |
| Rust | 19.548 | 2.078 | 32.324 | 4.156 |
| Python sqlite3 | 26.226 | 15.976 | 85.180 | 22.812 |
| R DBI + RSQLite | 18.693 | 14.366 | 498.775 | 97.242 |

Each process generates 50,000 pairs of integer IDs and amounts before the insert timer starts. One parameterized batch writes a new file in a single transaction. Each client materializes two ordered columns and computes a sum locally. Tai uses db_many and db_frame, Rust uses the system SQLite C interface with Vec pairs, Python uses executemany and fetchall, and R uses a parameter list and data.frame. These choices have different allocation costs. All processes returned 50,000 rows and 24,975,000. A separate Python connection rechecked row counts, ID ranges, amounts and sums after exit.

Medians of 10 measured processes per mode following a warmup, with rotating order. Wall time includes startup, input generation and output. Peak server process RSS measured with macOS /usr/bin/time -l. Compilation is excluded. Python 3.9.6, Rust 1.100.1 and Tai used system SQLite 3.51.0. R 4.6.2 used RSQLite 3.54.1 with SQLite 3.54.1 and synchronous FULL. Engine versions, row representations and language startup differ. This is a local file and warm filesystem workload, with no concurrent requests. Rust used less memory and read faster, while R had the lowest median insert time. Do not generalize this comparison to text columns or other workloads.

Run `python3 benchmarks/sqlite/compare.py ./tai` from the extracted package with Python, Rust, SQLite development headers, Rscript, DBI and RSQLite available. An optional second argument supplies an alternative Rscript executable. Running this replaces [raw.csv](raw.csv) and [summary.csv](summary.csv).
