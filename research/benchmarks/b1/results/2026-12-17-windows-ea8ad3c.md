# Benchmark 1, 2026-12-17

- os: Windows 11 (AMD64)
- cpu: AMD Ryzen 5 3600 6-Core Processor
- logical_cpus: 12
- tamp: tamp 0.0.0
- commit: ea8ad3c (uncommitted changes)
- rustc: rustc 1.97.1 (8bab26f4f 2026-07-14)
- python: 3.14.3
- runs per variant: 7 (after one warm-up run), interleaved

Median wall time in seconds (min-max), and medians relative to `rust_unchecked`.

| program | tamp | rust_unchecked | rust_checked | tamp / rust_unchecked | rust_checked / rust_unchecked |
|---|---|---|---|---|---|
| bsearch | 0.213 (0.207-0.214) | 0.200 (0.195-0.204) | 0.205 (0.200-0.237) | 1.06 | 1.02 |
| crc32 | 0.233 (0.229-0.236) | 0.236 (0.231-0.237) | 0.234 (0.229-0.235) | 0.99 | 0.99 |
| hashprobe | 0.135 (0.134-0.137) | 0.122 (0.122-0.126) | 0.120 (0.118-0.122) | 1.10 | 0.98 |
| heapsort | 0.157 (0.155-0.161) | 0.118 (0.117-0.120) | 0.120 (0.117-0.122) | 1.33 | 1.02 |
| lcs | 0.198 (0.197-0.202) | 0.181 (0.179-0.185) | 0.188 (0.184-0.189) | 1.09 | 1.04 |
| mandel | 0.174 (0.174-0.177) | 0.166 (0.162-0.169) | 0.165 (0.165-0.166) | 1.05 | 0.99 |
| matmul | 0.123 (0.119-0.128) | 0.103 (0.102-0.105) | 0.103 (0.102-0.106) | 1.19 | 1.00 |
| spectral | 0.083 (0.083-0.084) | 0.082 (0.079-0.085) | 0.087 (0.084-0.090) | 1.02 | 1.06 |
| tak | 0.185 (0.147-0.192) | 0.134 (0.118-0.151) | 0.134 (0.117-0.147) | 1.39 | 1.00 |

Check sites in the Tamp IR proven unnecessary by range analysis (proven / all):

| program | overflow `+ - *` | array bounds | integer conversions |
|---|---|---|---|
| bsearch | 3 / 5 | 2 / 3 | 1 / 1 |
| crc32 | 0 / 0 | 4 / 4 | 2 / 2 |
| hashprobe | 4 / 6 | 15 / 15 | 0 / 0 |
| heapsort | 8 / 23 | 8 / 24 | 1 / 1 |
| lcs | 6 / 7 | 13 / 13 | 2 / 2 |
| mandel | 0 / 2 | 0 / 0 | 0 / 0 |
| matmul | 19 / 19 | 8 / 8 | 0 / 0 |
| spectral | 24 / 30 | 12 / 12 | 0 / 0 |
| tak | 2 / 5 | 0 / 0 | 0 / 0 |
