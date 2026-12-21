# Tai 0.0.23 • Apple M5, macOS 26.6.2

Run `python3 benchmarks/metal/compare.py target/release/tai` from the project root. Six separate processes per configuration, rotating order. Square Float32 tensors filled with 1.5 and 2. First product includes device setup and explicit transfers, excludes input creation and checksum. Warm times are medians of per-process averages including one scalar read per synchronous product. Peak RSS from /usr/bin/time -l covers the whole process and does not measure total GPU memory. Resident mode calls to_metal once per input. Auto starts with host inputs.

| Side | Mode | Backend | First ms | Warm ms | Peak RSS MiB |
|---:|---|---|---:|---:|---:|
| 256 | auto | cpu | 2.167 | 0.047 | 9.688 |
| 256 | cpu | cpu | 1.954 | 0.047 | 9.688 |
| 256 | metal | metal | 55.960 | 0.696 | 19.930 |
| 256 | resident | metal | 56.747 | 0.703 | 19.898 |
| 512 | auto | cpu | 3.343 | 0.325 | 12.016 |
| 512 | cpu | cpu | 2.669 | 0.327 | 12.016 |
| 512 | metal | metal | 60.031 | 1.307 | 22.188 |
| 512 | resident | metal | 60.462 | 1.105 | 22.172 |
| 1024 | auto | cpu | 5.525 | 2.019 | 21.922 |
| 1024 | cpu | cpu | 5.358 | 2.020 | 21.938 |
| 1024 | metal | metal | 60.899 | 2.530 | 31.242 |
| 1024 | resident | metal | 60.734 | 2.458 | 31.203 |
| 1536 | auto | cpu | 12.261 | 6.486 | 45.625 |
| 1536 | cpu | cpu | 10.341 | 6.464 | 45.625 |
| 1536 | metal | metal | 60.127 | 4.531 | 46.203 |
| 1536 | resident | metal | 62.609 | 4.786 | 46.211 |
| 2048 | auto | cpu | 22.263 | 15.355 | 68.047 |
| 2048 | cpu | cpu | 20.724 | 15.368 | 68.047 |
| 2048 | metal | metal | 71.188 | 8.125 | 67.219 |
| 2048 | resident | metal | 70.872 | 9.989 | 67.203 |
| 3072 | auto | cpu | 66.845 | 62.052 | 128.555 |
| 3072 | cpu | cpu | 62.801 | 62.214 | 128.562 |
| 3072 | metal | metal | 75.642 | 43.696 | 127.180 |
| 3072 | resident | metal | 93.618 | 41.676 | 127.211 |
| 4096 | auto | metal | 125.631 | 134.939 | 211.195 |
| 4096 | cpu | cpu | 148.785 | 149.292 | 212.531 |
| 4096 | metal | metal | 125.213 | 138.264 | 211.195 |
| 4096 | resident | metal | 124.700 | 128.215 | 211.211 |

[Raw samples](raw.csv) and [earlier prototype](before.csv). At 4096 forced Metal peak RSS fell from 467.3 to 211.2 MiB after allowing page-aligned inputs to share storage on unified memory. Other allocations may require copies. Runs were separate and thermal conditions may differ. At 2048 repeated products benefit from Metal, while CPU has lower first-call latency. Auto conservatively favors first-call latency for host inputs. These measurements do not predict end-to-end training speed or other hardware.
