# Tai 0.0.11 on Apple M5

The two native programs differ in the source signature of fib only. One
declares the input and return as Int, the other omits both. Each measures
fib(34) internally. After one warm-up per executable, 20 measured rounds
alternated execution order and verified the answer 5702887 each time.

| Signature | Median ms | Executable bytes |
| --- | ---: | ---: |
| Explicit | 33.129 | 497040 |
| Inferred | 32.671 | 497040 |

The binaries were the same size but differed in content. The timing gap
is small and does not establish a general speed advantage. This test
excludes compilation and process startup. From the extracted ZIP run
`python3 benchmarks/inference/compare.py ./tai` to replace raw.csv.
