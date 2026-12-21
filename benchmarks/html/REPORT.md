# Tai 0.0.25 • HTML form on Apple M5

A single Python client posts `numbers=3%2C1%2C2` to the Tai dashboard over IPv4 loopback. The server decodes the form, calculates six summary statistics and renders an HTML document with six Declarative Shadow DOM components. Each request opens a new connection. The client validates the response type and all six results every time.

| Mode | Requests/s | Median µs | p95 µs | Peak server RSS MiB |
|---|---:|---:|---:|---:|
| Native | 8,245 | 111.38 | 153.48 | 2.281 |
| tai run | 7,961 | 113.42 | 157.81 | 2.625 |

Medians of six processes per mode, alternating order. Each process serves 50 warm-up and 1,000 measured requests, for 12,000 measured requests in total. Latency covers socket setup through close. Throughput also includes client validation. Peak RSS from macOS /usr/bin/time -l includes startup. Neither compilation nor startup is timed. This is a single local client. The benchmark excludes loading CSS and browser rendering. Results overlap between modes.

From the extracted package run `python3 benchmarks/html/compare.py ./tai` with Python and rustc installed to regenerate [raw.csv](raw.csv). Run `python3 scripts/check_html.py ./tai` to verify HTML, CSS, forms and standalone rendering.

Optional browser check with Python Playwright and Chromium installed — run `python3 benchmarks/html/browser.py ./tai` to verify layout, styles, Shadow DOM and form submission in both modes.
