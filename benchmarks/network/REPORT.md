# Tai 0.0.22 on Apple M5

## Training a binary classifier

Four XOR examples, two inputs, eight tanh units and one sigmoid output.
All runtimes start from the exact same 33 Float32 parameters exported by
Tai with seed 42. Full-batch mean squared error, Adam with learning rate 0.03,
500 epochs. The NumPy 2.0.2 reference uses explicit derivatives and a flat
optimizer state. Tai uses the sequential API and reverse-mode differentiation.

| Runtime | Training ms | Peak RSS MiB | Final MSE |
| --- | ---: | ---: | ---: |
| Tai native | 3.828 | 2.094 | 0.00006314 |
| Tai run | 3.998 | 2.500 | 0.00006314 |
| Python NumPy | 11.162 | 20.578 | 0.00006314 |

Nine measured independent processes per implementation after one discarded
round. Order rotates. Each prediction must match the reference Tai output
within 0.00002 and final MSE must be below 0.0001. This small workload
measures training-loop overhead and cannot establish speed for larger models.
These four points are the training data. The separate examples/classify.tai
example tests on six held-out points from a synthetic 21-row CSV.

## DataFrame memory

524,288 rows, eight feature columns and a target aliasing the same integer
array to isolate conversion overhead. One dense output, one epoch, Adam,
1,024 rows per batch without shuffling. The earlier internal 0.0.22 prototype
materialized both entire Float32 matrices before training. The released path
converts only the current batch. Both use the same initialized weights.

| Conversion | Training ms | Peak RSS MiB |
| --- | ---: | ---: |
| Whole table prototype | 60.013 | 28.422 |
| Current batch | 58.185 | 6.398 |

Ten measured independent processes per version after one discarded round.
The training loss and prediction sum over the first seven rows match in all
runs. The original DataFrame is resident in memory. Shuffling adds an index
per row. Independent input columns would use more memory.

Both tests report medians. Timers include training and input conversion
inside train, excluding process launch, compilation, data generation, model
initialization, file operations and final prediction. RSS covers each whole
process via /usr/bin/time -l. Raw data is in raw.csv and batch.csv.

Run on macOS with NumPy and rustc. The commands overwrite their respective
CSV files. The second command measures the released path alone unless a
second CLI path for the internal prototype is supplied.

```sh
python3 benchmarks/network/compare.py ./tai
python3 benchmarks/network/batch.py ./tai
```
