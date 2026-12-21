# Tai 0.0.27 AppKit on Apple M5

| Workload | Median wall ms | Median peak RSS MiB |
|---|---:|---:|
| Native, offscreen form and table | 198.685 | 53.789 |
| tai run, offscreen form and table | 201.341 | 54.203 |
| Native, form with insert and delete | 209.070 | 53.828 |
| tai run, form with insert and delete | 216.558 | 54.227 |
| Fibonacci, 0.0.26 CLI | 8.766 | 2.109 |
| Fibonacci, 0.0.27 CLI | 9.002 | 2.109 |
| Fibonacci, 0.0.26 native | 8.135 | 1.562 |
| Fibonacci, 0.0.27 native | 8.042 | 1.578 |

The Python harness times a fresh process from spawn to exit including /usr/bin/time -l. The AppKit cases use window_test in a logged-in macOS session, creating AppKit controls offscreen and setting up SQLite in memory. The click case uses two AppKit button actions, one row selection and a check for an empty final table. These are full test durations, not visible startup latency, idle RAM or per-click latency. Eight measured processes per UI case and 30 per CLI case after one warmup. Order alternates. Compilation excluded. Small differences in the CLI results fall within run-to-run variation. GUI memory includes the AppKit runtime.

From a package root run `python3 benchmarks/ui/compare.py ./tai /path/to/previous/tai`. The optional second path supplies the previous build. This replaces [raw.csv](raw.csv). To verify interactions and SQLite persistence run `python3 scripts/check_ui.py ./tai`.
