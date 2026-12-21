# Tai 0.0.24 HTTP on Apple M5

Single Python client requesting GET /health over IPv4 loopback, fresh TCP connection each time. Six alternating runs per mode, each with 50 warmups and 1,000 measured requests. Values below are medians of the six per-run statistics. Throughput includes client JSON validation. Latencies include connection setup through close and exclude validation. RSS from macOS /usr/bin/time -l covers the server process. Startup and build time excluded from throughput.

| Mode | Requests/s | Median µs | p95 µs | Peak RSS MiB |
|---|---:|---:|---:|---:|
| native | 10272.274 | 87.313 | 114.792 | 2.016 |
| run | 11020.868 | 83.396 | 114.625 | 2.320 |

Throughput ranges overlap. This test includes Python and the OS networking stack. It does not measure concurrent traffic, remote traffic or an application with database calls.

From the extracted folder run `python3 benchmarks/web/compare.py ./tai` to regenerate [raw.csv](raw.csv) with Rust and Python installed. Run `python3 scripts/check_web.py ./tai` for the HTTP behavior checks.
