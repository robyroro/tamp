# Experiment: loop rotation and earlier block sealing

Question: why is `matmul` 1.75 times slower than rustc (benchmark 1, run
2), and what fixes it?

## Diagnosis

The inner loop `for k in 0..64 { s = s + (a[(i*64)+k] * b[(k*64)+j]); }`
has every check proven unnecessary. Its additions into `s` form a chain,
each waiting for the previous one; rustc's loop runs at about the speed of
that chain, Tamp's took about twice as long per iteration.

Hand-written variants of the kernel, built by the previous compiler with
the earlier block sealing described below, and timed at six code
placements (an unused function of K = 0, 1, 2, 3, 5, 8 statements before
`main`, as in the range-analysis experiment). These were exploratory
measurements whose scripts are not kept; the columns give the fastest,
median and slowest of the six placements:

| variant | fastest | median | slowest |
|---|---|---|---|
| as written | 0.157 | 0.161 | 0.208 |
| `while true { ...; k = k + 1; if k >= 64 { break; } }` (test at the bottom) | 0.128 | 0.133 | 0.135 |
| unrolled four times | 0.127 | 0.129 | 0.131 |

The loop as written is slow and sensitive to placement (0.208 s unpadded,
the placement benchmarked); with the test at the bottom it is close to the
unrolled version, which is at the limit of the addition chain. Unrolling
adds little once the loop is rotated.

Two other findings:

- Cranelift did not move `i * 64` out of the loop. The loop header carried
  `i` and `j` as block parameters passed back unchanged on every
  iteration, so they did not look loop-invariant. cranelift-frontend
  removes such parameters when each block is sealed as soon as its
  predecessors are known; Tamp sealed every block at the end.
- Writing the invariant by hand, `let ik = i * 64` before the loop, loses
  the proof of `a[ik + k]`: range analysis widens `ik` at the loop head.
  Transformations of loops should therefore run on IR whose checks are
  already marked, or before range analysis only if they keep its patterns.

## Change

- `crates/tamp-ir/src/loops.rs`: loop rotation (decision 0014). The
  one-block condition of a loop (at most 16 instructions) is copied into
  every block that closes the loop, so each iteration tests at the bottom
  and branches straight back. The condition runs as often and at the same
  points as before.
- `crates/tamp-codegen/src/emit.rs`: each block is sealed as soon as its
  last incoming edge has been emitted.
- `crates/tamp-ir/src/ranges.rs`: a running-total counter may be
  incremented in the loop head itself, as it is in a rotated loop whose
  head is the whole body (every cycle through the head runs that
  increment). Without this, `sumsq` lost the proof of its running total.
  Every range-analysis unit test now also runs on rotated loops and must
  prove the same operations; on the benchmark programs no proof is lost.

## Timing

Previous compiler (d6e3a0b) against the new one, median of 15 interleaved
runs, `run.py` of the range-analysis experiment
([results-b1.csv](results-b1.csv), [results-b0.csv](results-b0.csv)):

| program | old (s) | new (s) | new / old |
|---|---|---|---|
| matmul | 0.194 | 0.116 | **0.598** |
| dot_i32_wrap | 0.113 | 0.080 | **0.712** |
| sieve | 0.788 | 0.588 | **0.746** |
| sieve_wrap | 0.785 | 0.585 | **0.745** |
| lcs | 0.219 | 0.193 | 0.878 |
| dot_i32 | 0.113 | 0.101 | 0.896 |
| bsearch | 0.221 | 0.205 | 0.929 |
| collatz | 0.593 | 0.562 | 0.948 |
| collatz_wrap | 0.579 | 0.553 | 0.955 |
| heapsort | 0.153 | 0.150 | 0.975 |
| hashprobe | 0.132 | 0.129 | 0.975 |
| fib, fib_wrap, spectral, mandel, crc32, tak | | | 0.991-1.004 |
| sumsq | 0.213 | 0.220 | 1.033 |
| sumsq_wrap | 0.213 | 0.219 | 1.030 |

Placement test (`placement.py`, median of 11 runs;
[results-placement-matmul.csv](results-placement-matmul.csv),
[results-placement-sumsq.csv](results-placement-sumsq.csv)):

| K | matmul old / new (s) | new / old | sumsq old / new (s) | new / old |
|---|---|---|---|---|
| 0 | 0.183 / 0.108 | 0.591 | 0.231 / 0.243 | 1.052 |
| 1 | 0.145 / 0.119 | 0.818 | 0.248 / 0.245 | 0.989 |
| 2 | 0.145 / 0.120 | 0.828 | 0.237 / 0.230 | 0.969 |
| 3 | 0.145 / 0.120 | 0.826 | 0.239 / 0.233 | 0.976 |
| 5 | 0.145 / 0.118 | 0.814 | 0.236 / 0.230 | 0.971 |
| 8 | 0.144 / 0.120 | 0.830 | 0.236 / 0.229 | 0.968 |

`matmul` is 17-19% faster at every placement and 41% faster at the one
benchmarked, where the old build was slow; the new build takes
0.108-0.120 s at all six. `sumsq` is slower only unpadded and 1-3% faster
elsewhere. Its rotated loop still ends in a jump: the edge back into the
body moves a register, so Cranelift puts that move in a block of its own.

The two code changes were also measured separately: rotation alone
against rotation with earlier sealing
([results-sealing-b1.csv](results-sealing-b1.csv),
[results-sealing-b0.csv](results-sealing-b0.csv),
[results-sealing-placement-matmul.csv](results-sealing-placement-matmul.csv)).
Sealing changes every program by less than 1% except `matmul` (0.830);
the placement test puts that at 0.839 unpadded and 0.963-0.997 at the
other five placements, so its own gain is small (0-4%) where placement
does not dominate, and it was not slower anywhere.

## Correctness

Unit tests in `loops.rs` run each program before and after rotation, and
after inlining, rotation and range analysis, and compare output and trap:
`for` and `while` loops, nested loops, a loop that never runs, `break`
and `continue`, conditions that print or trap on their last evaluation, and
conditions spanning several blocks (`&&`), which are left alone. They
also check that every eligible back edge was rotated and no other block
changed. The golden test `loop_conditions` checks condition evaluation
order at both optimization levels. The three differential tests (800
programs each, seed 12220000) compare rotated native code with the
interpreter and with `-O0` code, which is not rotated.

A first version took any jump into a header that the header could reach
as closing a loop. In nested loops that includes the inner loop's entry,
reachable through the outer loop: the condition was copied there too.
That was correct but not rotation, and it left a header copy whose
bounds check could not be proven. Back edges are now found by a
depth-first search.

## Conclusion

Adopted. `matmul` comes close to rustc's time on this machine (0.116 s
here; rustc without checks had medians of 0.114 s and 0.127 s in
benchmark 1's two recorded runs, measured on other occasions), and three
programs dominated by tight loops are 25-29% faster. Benchmark 1 run 3
measures both in the same session.
