# Experiment: self tail calls as loops, and grouped stack checks

Question: do turning a function's calls to itself as its last action into
jumps, and checking the stack budget once per block instead of before
every call (decision 0015), reduce the cost of calls that cannot be
inlined (`tak`, `fib`), and do they slow anything down?

## What changes in the IR and in native code

Calls left in the IR (`emit-ir`, default optimization):

| program | before | after |
|---|---|---|
| tak | 5 | 4: the outer `tak(..)` of `tak(tak(..), tak(..), tak(..))` is a jump |
| fib | 3 | 3: `fib(n-1)+fib(n-2)` adds after the calls, so neither is a tail call |

Stack checks: one per block with calls instead of one per call. In `tak`
the three remaining calls of the recursive case share a block, and so do
`fib`'s two calls.

## Timing

Old compiler (d0c917d) against new, median of 21 interleaved runs,
`run.py` of the range-analysis experiment
([results-b1.csv](results-b1.csv), [results-b0.csv](results-b0.csv)):

```
python -I research/benchmarks/experiments/range-analysis/run.py OLD NEW --dir research/benchmarks/b1/programs --runs 21 --programs tak,spectral,matmul,mandel,heapsort,hashprobe,lcs,crc32,bsearch --out <abs path>/results-b1.csv
python -I research/benchmarks/experiments/range-analysis/run.py OLD NEW --runs 21 --programs fib,fib_wrap,collatz,sumsq,sieve,dot_i32 --out <abs path>/results-b0.csv
```

| program | old (s) | new (s) | new / old |
|---|---|---|---|
| tak | 0.187 | 0.149 | **0.795** |
| fib | 0.133 | 0.125 | **0.943** |
| fib_wrap | 0.146 | 0.134 | **0.916** |
| spectral | 0.084 | 0.084 | 0.994 |
| matmul | 0.125 | 0.125 | 1.000 |
| mandel | 0.175 | 0.175 | 0.999 |
| heapsort | 0.159 | 0.157 | 0.992 |
| hashprobe | 0.136 | 0.136 | 0.998 |
| lcs | 0.201 | 0.200 | 0.993 |
| crc32 | 0.231 | 0.231 | 1.002 |
| bsearch | 0.215 | 0.214 | 0.993 |
| collatz | 0.580 | 0.579 | 0.998 |
| sumsq | 0.247 | 0.249 | 1.006 |
| sieve | 0.615 | 0.613 | 0.996 |
| dot_i32 | 0.117 | 0.117 | 1.003 |

The two parts separately: `fib` has no tail call, so its 6-8% is the
grouped checks alone. `tak` built with `-O0` on both compilers, where
only the checks differ (no tail calls, no inlining, no loop rotation),
went from 0.183 s to 0.174 s (0.951, median of 21 interleaved runs), so
of `tak`'s 0.795 about 0.95 comes from the checks and 0.84 from the tail
call. The programs without recursion change by less than 1%, within
what code placement alone moves them (experiments/inlining).

## Correctness

Unit tests in `tailcalls.rs` interpret each program before and after the
pass, and again after the whole optimizing pipeline, and compare output
and trap: tail calls in either branch, as the whole body, after an early
`return`, in a function without a result, arguments that swap parameters,
an argument that traps on the last round, an argument that calls a
function that prints, and the calls that must stay (result used, another
function called, array argument). The golden program
`tests/programs/run/tail_calls.tamp` runs natively with and without
optimizations and in the interpreter. The integer differential generator
now makes half of its programs call a helper that calls itself as its
last action zero to four times, with new arguments computed (and possibly
trapping) each round. A CLI test checks that a tail recursion 10 million
deep finishes with optimizations and traps with `stack_overflow` at
`-O0`, and that calls in one block are checked together before the first.

Two interpreter-limit tests used `fn f(n:i64)->i64{f(n+1)}` to reach
the call-depth and memory limits. That call is now a tail call, so with
optimizations the program loops until `n` overflows; the tests now
recurse with `f(n+1)+1`.

## Conclusion

Adopted. `tak` is 20% faster and `fib` 6-8% faster; nothing else changes
by more than 1%.
