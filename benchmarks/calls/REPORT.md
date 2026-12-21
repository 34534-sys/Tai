# Native recursive calls on Apple M5

Fibonacci(34) with runtime input, one warm-up per executable followed by 15
rotating rounds. Each program times computation internally before output.
The runner checks every answer against 5702887. Median time was 60.95 ms
for Tai 0.0.9, 33.74 ms for Tai 0.0.10 and 26.25 ms for Rust. Rust uses
checked arithmetic and has no explicit recursion limit. Tai checks call depth.
Run python3 benchmarks/calls/compare.py /path/to/old/tai ./tai to replace raw.csv.
