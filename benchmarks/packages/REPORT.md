# Tai 0.0.28 package benchmark on Apple M5

| Operation | 0.0.27 ms | 0.0.28 ms | 0.0.27 peak MiB | 0.0.28 peak MiB | Samples per version |
|---|---:|---:|---:|---:|---:|
| list | 33.953 | 21.590 | 3.648 | 2.594 | 8 |
| test | 433.381 | 25.905 | 4.281 | 4.117 | 8 |
| Cold release build | 1430.388 | 1452.474 | 237.094 | 237.984 | 3 |
| Warm release build | 73.674 | 70.274 | 30.812 | 30.828 | 3 |
| tree | — | 20.991 | — | 2.617 | 8 |
| lock --check | — | 21.538 | — | 2.594 | 8 |
| vendor | — | 61.170 | — | 3.891 | 4 |

The synthetic project contains 32 local libraries with one shared package. Each library includes a 32 KiB comment file to exercise dependency validation. There are 32 test files, each importing a different library. The app imports two libraries and prints 84. The snapshot contains 167 files totaling 1,061,684 bytes measured as logical file sizes. The source workspace is moved away before building the snapshot.

Each result is a median of fresh processes measured on macOS with a Python wall clock around /usr/bin/time -l, including startup. Peak RSS is the maximum reported by time for the command, including compiler work for builds. The harness alternates version order and excludes one warmup per non-build operation. Cold means the target binary is absent, not a cold OS file cache. Warm builds must report fresh. Both binaries must print 84. Three builds are insufficient to claim a compile speed change.

This suite benefits from reusing verified dependency sources across files within one test invocation. Small suites and applications dominated by business logic will see different gains. Each test still runs in a separate VM. Version 0.0.27 has no export command. An earlier 0.0.28 prototype that synced each temporary file took 578.115 ms to export the same fixture in a separate run. The final version writes to staging and publishes the finished directory with an exclusive rename on macOS. It makes no power-loss durability guarantee for newly exported copies.

From the extracted package use `python3 benchmarks/packages/compare.py ./tai /path/to/previous/tai` with rustc on PATH. Omit the second path for a single-version measurement. This replaces [raw.csv](raw.csv) and [summary.csv](summary.csv). The [prototype samples](prototype.csv) are archived separately. Use `python3 scripts/check_packages.py ./tai` for correctness checks.
