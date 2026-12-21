# Differential tests against R

Run from the Tai source root with a local Rscript installation.

```sh
python3 scripts/stats/compare.py target/release/tai
```

To use the saved R 4.6.0 (WebR 0.6.1) numeric output of cases.R instead, run

```sh
python3 scripts/stats/compare.py target/release/tai scripts/stats/reference.txt
```

Each of 100 data sets contributes nine numbers in the order mean, median,
sample standard deviation, variance, quantile, correlation, intercept,
slope and prediction. Both the interpreter and release executable matched
all 900 reference values with maximum absolute error 3.997e-15 on Apple M5
for Tai 0.0.13. This is a numerical check only. It does not compare speed.
