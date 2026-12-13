# Experiment: removing overflow checks proven unnecessary

Question: does the range analysis of
[decision 0012](../../../../docs/decisions/0012-range-analysis.md) make
benchmark 0's checked programs faster?

Setup: AMD Ryzen 5 3600, Windows 11, 2026-12-13. `base` is the compiler at
commit `6c7aca8` (before the analysis), `new` the compiler at commit
`69708ad`. Both are release builds; each program's checked variant is
built with both and run interleaved ([run.py](run.py)), median of 11 runs.
Data: [results.csv](results.csv).

Checks removed in each program (`tamp emit-ir`):

| program | proven / still checked `+ - *` | which are proven |
|---|---|---|
| collatz | 0 / 3 | none |
| sumsq | 2 / 1 | `i*i`, `i+1`; the accumulator `s+…` stays checked |
| sieve | 2 / 2 | `i*i`, `j+i` |
| fib | 2 / 1 | `n-1`, `n-2` (under `n >= 2`) |
| dot_i32 | 1 / 3 | `i*7` in set-up; the hot loop works on array elements |

| program | base (s) | new (s) | new / base |
|---|---|---|---|
| collatz | 0.539 | 0.539 | 1.000 |
| sumsq | 0.285 | 0.237 | **0.831** |
| sieve | 0.698 | 0.727 | 1.042 |
| fib | 0.115 | 0.116 | 1.013 |
| dot_i32 | 0.140 | 0.140 | 0.998 |

Two more runs of sieve and fib with 21 runs each gave sieve 1.046 and
1.048, fib 1.010 and 1.011.

## The sieve result

The new inner loop of `sieve` has the same instructions as the old one
minus two `jo` branches (checked with `dumpbin /disasm`). To test whether
the slowdown comes from where the code lands rather than from what it
does, [placement.py](placement.py) prepends an unused function of K
statements, which moves all later code, and repeats the A/B (median of 9):

| K | base (s) | new (s) | new / base |
|---|---|---|---|
| 0 | 0.696 | 0.728 | 1.046 |
| 1 | 0.729 | 0.732 | 1.003 |
| 2 | 0.731 | 0.739 | 1.011 |
| 3 | 0.737 | 0.732 | 0.993 |
| 5 | 0.735 | 0.734 | 0.999 |
| 8 | 0.741 | 0.734 | 0.991 |

The new build takes 0.728-0.739 s at every placement. The old build takes
0.729-0.741 s at every placement except K = 0, the unpadded program, where
it takes 0.696 s. The 4.5% comes from that one fast placement of the old
build, not from a cost of the change. The 1% on `fib` was not investigated further.

## Conclusion

Adopted. `sumsq` is 17% faster; the other four programs are within 1% or
within the placement effect above. The remaining checks in the hot loops
are on values the analysis cannot bound: accumulators, array elements,
call results.

## Part 2: bounds checks, conversions and running totals

Commit `de098d3` extends the analysis to array bounds checks, integer
conversions, and running totals bounded by their loop's trip count
(decision 0012). `base` is now the compiler at commit `d1363e2`, `new`
the one at `de098d3`; same machine and method, same day. Data:
[results-2-checked.csv](results-2-checked.csv),
[results-2-wrapping.csv](results-2-wrapping.csv).

Checks left in each hot loop after the change: `sumsq` none; `dot_i32`
the two on `d + a[i]*b[i]` (array element values), its bounds checks are
gone; `sieve` none in the inner loops (`t + sieve()` adds a call result);
`collatz` and `fib` unchanged (no loop bound, call results).

| program | checked: new / base | wrapping: new / base |
|---|---|---|
| collatz | 1.002 | 0.987 |
| sumsq | **0.858** | 1.007 |
| sieve | 0.995 | 1.051 |
| fib | 0.998 | 1.000 |
| dot_i32 | **0.837** | 0.995 |

The wrapping builds lose only bounds checks. `sieve_wrap` looked 5%
slower, so the placement test was repeated for both sieve variants
(`placement.py --program sieve_wrap`, median of 9 runs):

| K | sieve base / new (s) | new / base | sieve_wrap base / new (s) | new / base |
|---|---|---|---|---|
| 0 | 0.753 / 0.756 | 1.004 | 0.733 / 0.766 | 1.045 |
| 1 | 0.751 / 0.667 | 0.888 | 0.764 / 0.673 | 0.880 |
| 2 | 0.764 / 0.668 | 0.874 | 0.768 / 0.682 | 0.887 |
| 3 | 0.768 / 0.668 | 0.870 | 0.778 / 0.681 | 0.876 |
| 5 | 0.756 / 0.680 | 0.900 | 0.770 / 0.687 | 0.892 |
| 8 | 0.753 / 0.656 | 0.872 | 0.783 / 0.687 | 0.878 |

At every placement but the unpadded one, both sieve variants are 10-13%
faster with the change. At K = 0, the program as benchmarked, the new
build lands on a slow placement and the gain disappears; this time it is
the new build that is unlucky there, the mirror of the result above. Code
placement moves `sieve` by up to 13% on this machine, more than most
effects measured here.

Conclusion: adopted. `sumsq` and `dot_i32` are 14-16% faster when
checked, `sieve` 10-13% faster in both variants at most placements, the
rest unchanged.
