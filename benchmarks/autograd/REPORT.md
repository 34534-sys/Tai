# Tai 0.0.21 training on Apple M5

Measured with the installed Tai v0.0.21 release build.
One full batch contains all four XOR inputs. Two dense layers have widths
3 and 1. The hidden layer uses ReLU. All three implementations start with
the same Float32 weights and biases and use SGD at 0.1 to minimize MSE.
Tai uses automatic differentiation. NumPy 2.0.2 uses hand-written derivatives
for the same model. This is a small training-loop test with substantial per-op
overhead. It cannot predict large-model performance or generalization.

| Epochs | Runtime | Train ms | Peak RSS MiB | Final MSE |
| ---: | --- | ---: | ---: | ---: |
| 500 | Tai native | 3.387 | 2.031 | 1.0724e-09 |
| 500 | Tai run | 4.053 | 2.398 | 1.0724e-09 |
| 500 | Python NumPy | 7.743 | 20.586 | 1.0724e-09 |
| 10000 | Tai native | 65.541 | 2.023 | 5.0726e-13 |
| 10000 | Tai run | 76.477 | 2.391 | 5.0726e-13 |
| 10000 | Python NumPy | 152.351 | 20.578 | 5.0726e-13 |

Median of eight independent process runs after one discarded run. Order
rotates each round. Timers cover the training loop, excluding compilation,
process startup, imports, input setup and final prediction. Peak resident size
covers the whole process using /usr/bin/time -l. The harness checks every
prediction against the truth table within 0.001 and recomputes MSE.
All 48 records are in raw.csv. Run from the unpacked folder on macOS with
rustc and NumPy available to regenerate them.

```sh
python3 benchmarks/autograd/compare.py ./tai
```
