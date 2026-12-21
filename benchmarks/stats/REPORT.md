# R reference for Tai 0.0.13

reference.txt contains the 25 numeric entries of values in reference.R, evaluated
with R 4.6.0 via WebR 0.6.1. The source tree test tests/stats.rs compares each
entry with Tai run and native build at absolute tolerance 1e-12.
To regenerate with a local R installation use
`Rscript --vanilla benchmarks/stats/reference.R > benchmarks/stats/reference.txt`.
Run `./tai run benchmarks/stats/check.tai` in the extracted package.
The order is mean, median, sample standard deviation, sample variance, five
type 7 quantiles, six summary fields, six standard scores, correlation,
intercept, slope and prediction. The test measures agreement on these data only.
