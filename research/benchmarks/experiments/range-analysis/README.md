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

## Part 3: shifts by known amounts

Benchmark 1 found checks kept on values whose range follows from a right
shift by a constant: `u8(x >> 56)` in `crc32`, `u8(x >> 62)` in `lcs`, the
hash index `(k *% c) >> 51` in `hashprobe`. The analysis gave `x >> s` on
a nonnegative `x` the range of `x` itself, whatever `s` was, and `<<` the
full range of its type.

Change: an interval for `<<` and `>>` from the four corners (smallest and
largest operand, smallest and largest shift amount). Only amounts in
`0..bits` are considered, since the others trap. `>>` is monotone in both
the operand and the amount, so the corners give its exact range. `<<` drops
high bits, so its corners are used only if none of them falls outside the
type; otherwise it keeps the full range.

On benchmark 1 this proves 6 more check sites: one conversion each in
`crc32` and `heapsort`, two in `lcs`, and in `hashprobe` both table loads
and the `h + 1` of the probe step `(h + 1) & 8191`. Only `hashprobe`'s are in a timed loop;
the others are in code that generates input data.

Timing, old (f461b1b) against new compiler, median of 21 interleaved runs
([results-3-shifts.csv](results-3-shifts.csv)):

```
python -I research/benchmarks/experiments/range-analysis/run.py OLD NEW --dir research/benchmarks/b1/programs --runs 21 --programs crc32,lcs,hashprobe,heapsort --out results-3-shifts.csv
```

| program | base (s) | new (s) | new / base |
|---|---|---|---|
| crc32 | 0.237 | 0.238 | 1.002 |
| lcs | 0.220 | 0.220 | 1.003 |
| hashprobe | 0.174 | 0.168 | 0.962 |
| heapsort | 0.168 | 0.169 | 1.006 |

The `hashprobe` difference is within the range of code-placement effects,
so the placement test was run on it (median of 11 runs,
[results-3-placement.csv](results-3-placement.csv)):

| K | base (s) | new (s) | new / base |
|---|---|---|---|
| 0 | 0.190 | 0.181 | 0.954 |
| 1 | 0.185 | 0.180 | 0.970 |
| 2 | 0.184 | 0.178 | 0.971 |
| 3 | 0.185 | 0.180 | 0.973 |
| 5 | 0.181 | 0.178 | 0.981 |
| 8 | 0.184 | 0.180 | 0.976 |

The new build is faster at every placement, by 1.9-4.6%.

Correctness: unit tests at the shift limits (an amount one less than
needed keeps the check; a left shift that can lose bits stays unbounded),
golden tests `range_shifts` and `trap_range_shift`, and a third kind of
generated program in the range differential test: pseudo-random 64-bit
values shifted into a narrower type or used as an array index, by the
exact amount needed, one more, or one less. 500 programs (seed 10200000)
agreed between native code and the interpreter; 145 were shift programs,
of which 122 had a shift-based proven conversion and 127 a proven index.

Conclusion: adopted. `hashprobe` is 2-5% faster; the other programs are
unchanged, as expected for checks outside their timed loops.
