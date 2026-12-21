# Tai 0.0.20 Float32 tensor products on Apple M5

Native Tai and Python NumPy 2.0.2 multiply two dense square Float32 inputs
filled with 1.5 and 2.0. Time includes allocating the output and reading one
entry per repetition. It excludes process launch, imports, compilation, input
setup and one warm-up. The harness checks the full warm-up sum and the sum
of sampled outputs. Peak RSS includes the entire process. Each cell is the
median of per-process averages across eight independent runs in rotating
order. See raw.csv for all 160 samples including repetition counts.

| Size | Auto ms | 1 worker ms | 8 workers ms | NumPy ms | Auto MiB | NumPy MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 0.00905 | 0.00917 | 0.01152 | 0.00441 | 1.781 | 20.461 |
| 128 | 0.00958 | 0.06866 | 0.05095 | 0.01070 | 9.000 | 20.383 |
| 256 | 0.04707 | 0.53462 | 0.13744 | 0.04681 | 9.555 | 20.961 |
| 512 | 0.33017 | 4.33503 | 0.85824 | 0.32203 | 11.922 | 23.211 |
| 1024 | 2.02180 | 39.35744 | 6.86362 | 1.99767 | 21.789 | 33.258 |

Auto attempts Apple Accelerate SGEMM on macOS for m*k*n >= 2,000,000.
Explicit worker counts use Tai's own CPU path with NEON for aligned shapes.
The system library controls its own threading. NumPy ran with default settings.
Loading Accelerate can increase first-call latency and RSS. Results describe
warm matrix products on this machine only. This benchmark does not measure
training, GPU compute or general language performance.

Run on macOS with rustc, NumPy and at least eight logical CPUs. This command
replaces raw.csv and summary.csv.

```sh
python3 benchmarks/tensor/compare.py ./tai
```
