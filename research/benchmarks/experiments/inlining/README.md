# Experiment: inlining small leaf functions

Question: does inlining small functions that make no calls (decision
0013) close part of the gap to rustc found by benchmark 1, and does it
slow anything down?

## What changes in the IR

Calls left in each program's IR, without (`emit-ir -O0`) and with
inlining:

| program | calls before | calls after |
|---|---|---|
| spectral | 4 | 0 |
| hashprobe | 6 | 0 |
| lcs | 2 | 0 |
| heapsort, bsearch, collatz, collatz_wrap | 1 | 0 |
| tak, fib, fib_wrap (recursive) | 5, 3, 3 | unchanged |
| sieve, sieve_wrap (callee declares an array) | 1 | unchanged |

Range analysis then proves the checks of inlined code with the caller's
values: in `spectral` all 24 overflow checks of the four inlined copies of
`a(i,j)` (the 6 still counted belong to the original function, still
compiled), and in `hashprobe` all 11 bounds checks.

## Timing

Old compiler (ca03846) against new, median of 21 interleaved runs,
`run.py` of the range-analysis experiment with `--dir` and `--out`
([results-b1.csv](results-b1.csv), [results-b0.csv](results-b0.csv)):

```
python -I research/benchmarks/experiments/range-analysis/run.py OLD NEW --dir research/benchmarks/b1/programs --runs 21 --programs spectral,hashprobe,heapsort,lcs,bsearch --out <abs path>/results-b1.csv
python -I research/benchmarks/experiments/range-analysis/run.py OLD NEW --runs 21 --programs collatz,collatz_wrap --out <abs path>/results-b0.csv
```

| program | old (s) | new (s) | new / old |
|---|---|---|---|
| spectral | 0.181 | 0.116 | **0.638** |
| hashprobe | 0.192 | 0.169 | **0.880** |
| heapsort | 0.188 | 0.185 | 0.985 |
| lcs | 0.242 | 0.257 | 1.065 |
| bsearch | 0.255 | 0.255 | 0.998 |
| collatz | 0.623 | 0.651 | 1.044 |
| collatz_wrap | 0.637 | 0.636 | 1.000 |

`lcs` inlines only a call made while generating its input, outside the
timed loop, and `collatz` inlines a call made once per 100-odd iterations
of the loop inside it; neither slowdown should come from the change
itself. The placement test (`placement.py --out`, median of 11 runs,
[results-placement-collatz.csv](results-placement-collatz.csv),
[results-placement-lcs.csv](results-placement-lcs.csv)):

| K | collatz old / new (s) | new / old | lcs old / new (s) | new / old |
|---|---|---|---|---|
| 0 | 0.616 / 0.631 | 1.025 | 0.222 / 0.238 | 1.072 |
| 1 | 0.737 / 0.601 | 0.815 | 0.235 / 0.221 | 0.936 |
| 2 | 0.741 / 0.605 | 0.817 | 0.245 / 0.229 | 0.933 |
| 3 | 0.750 / 0.619 | 0.825 | 0.237 / 0.221 | 0.933 |
| 5 | 0.748 / 0.606 | 0.810 | 0.233 / 0.220 | 0.947 |
| 8 | 0.739 / 0.603 | 0.816 | 0.235 / 0.219 | 0.931 |

Both slowdowns appear only at K = 0, the unpadded program as benchmarked,
where the old build happens to sit on a fast placement: the old `collatz`
takes 0.62 s there and 0.74-0.75 s everywhere else, while the new one
takes 0.60-0.63 s at every placement. At the other placements the new
build is faster for both programs. For `lcs` that gain cannot be
attributed to removing calls, which are not in its timed loop.

## Correctness

Unit tests in `inline.rs` interpret each program before and after
inlining, and again after range analysis, and compare output and trap:
one-block and multi-block callees, loops, early returns, an array
parameter, values computed before the call and used after it, traps
inside the inlined code, nested leaves inlined in rounds, and the cases
that must not be inlined. The integer differential generator calls a
helper function from `main`; in 800 programs (seed 11210000), 726 had
calls and every one was inlined, and all agreed with the interpreter and
with `-O0` native code.

Running that test exposed an older lowering bug, fixed separately (see
the CHANGELOG): many generated programs had failed to compile, which the
test had counted as agreement.

## Conclusion

Adopted. `spectral` is 36% faster and `hashprobe` 12% faster; no
slowdown survives the placement test. Recursive calls (`tak`, `fib`) are
unaffected.
