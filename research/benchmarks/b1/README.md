# Benchmark 1: a broader program set, Tamp against Rust

## Question

Benchmark 0 measured the cost of overflow checks on five small kernels.
Benchmark 1 asks, on a wider set of programs: how far is Tamp's native
code from rustc's, where does the difference come from, and how many of
Tamp's checks does range analysis remove in code not written for it?

## Method

Nine programs in [programs/](programs/), each in Tamp and in Rust, written
to do the same work in the same order (floating-point sums are not
reassociated in either language). Every pair prints the same output; the
harness aborts otherwise.

| program | exercises |
|---|---|
| `matmul` | `f64` 64x64 matrix product, triple loop, computed indices |
| `mandel` | `f64` Mandelbrot iteration, data-dependent loop exit |
| `spectral` | spectral norm: `f64` division and 40 million calls of a small function |
| `heapsort` | data-dependent array indices, swaps, branches |
| `hashprobe` | open-addressing hash table: wrapping multiply, shifts, probing loop, a function taking an array |
| `lcs` | dynamic programming over two rows, `u8` and `i32` arrays, row copies |
| `crc32` | table-driven CRC-32: `u32` shifts and xor, table lookups |
| `bsearch` | binary search: unpredictable branches, `(lo+hi)/2` |
| `tak` | Takeuchi function: deep recursion, calls only |

Builds: `tamp build` (default optimization), and `rustc -C opt-level=3` with
`overflow-checks` off and on. Rust's array accesses are bounds-checked
like Tamp's. `std::hint::black_box` on the inputs keeps rustc from
computing results at compile time. Tamp's language limits shaped the
programs: no heap, arrays of at most 64 KiB, arrays cannot be returned or
changed through parameters, so in-place algorithms are written in one
function.

[run.py](run.py) builds the three variants, checks their output, runs each
once to warm up and then `--runs` times interleaved, and writes every
measurement and a summary to [results/](results/). It also counts the
check sites in each Tamp program's IR (`tamp emit-ir`) and how many range
analysis proved unnecessary. These are places in the code, not checks
executed.

```
cargo build --release
python -I research/benchmarks/b1/run.py --runs 7
```

## Run 1 (2026-12-13, commit d16a259)

AMD Ryzen 5 3600, Windows 11, rustc 1.97.1. Data:
[results/2026-12-13-windows-d16a259.csv](results/2026-12-13-windows-d16a259.csv);
summary with min-max ranges:
[results/2026-12-13-windows-d16a259.md](results/2026-12-13-windows-d16a259.md).

| program | tamp (s) | rust unchecked (s) | rust checked (s) | tamp / rust unchecked | rust checked / unchecked |
|---|---|---|---|---|---|
| crc32 | 0.233 | 0.234 | 0.234 | 1.00 | 1.00 |
| mandel | 0.181 | 0.169 | 0.169 | 1.07 | 1.00 |
| bsearch | 0.229 | 0.201 | 0.206 | 1.14 | 1.02 |
| lcs | 0.228 | 0.190 | 0.196 | 1.20 | 1.03 |
| hashprobe | 0.172 | 0.127 | 0.124 | 1.35 | 0.97 |
| heapsort | 0.174 | 0.126 | 0.129 | 1.38 | 1.02 |
| spectral | 0.152 | 0.085 | 0.092 | 1.78 | 1.08 |
| matmul | 0.222 | 0.114 | 0.118 | 1.94 | 1.04 |
| tak | 0.190 | 0.044 | 0.125 | 4.33 | 2.84 |

Check sites proven unnecessary (proven / all):

| program | overflow `+ - *` | array bounds | integer conversions |
|---|---|---|---|
| bsearch | 3 / 5 | 2 / 3 | 1 / 1 |
| crc32 | 0 / 0 | 4 / 4 | 1 / 2 |
| hashprobe | 0 / 3 | 0 / 5 | 0 / 0 |
| heapsort | 4 / 19 | 8 / 24 | 0 / 1 |
| lcs | 6 / 7 | 13 / 13 | 0 / 2 |
| mandel | 0 / 2 | 0 / 0 | 0 / 0 |
| matmul | 19 / 19 | 8 / 8 | 0 / 0 |
| spectral | 0 / 6 | 12 / 12 | 0 / 0 |
| tak | 2 / 5 | 0 / 0 | 0 / 0 |

## Observations

1. **Tamp is 1.00-1.94 times slower than rustc without checks on the
   eight loop programs, and 4.33 times on `tak`.** It matches rustc on
   `crc32` and is within 20% on `mandel`, `bsearch` and `lcs`.

2. **Checks are not the main gap.** Rust's checked builds are within 8%
   of its unchecked ones on the loop programs, so rustc's checks cost
   little there too. `matmul`, the slowest loop program relative to Rust,
   has every check proven unnecessary and so none at run time.

3. **`matmul`: loop code generation.** In the disassembly of the inner
   loop, Tamp's code recomputes both element addresses (`i*64+k`,
   `k*64+j`) with a shift and an add on every iteration, tests the loop
   condition at the top and jumps back from the bottom (two taken
   branches per iteration), and is not unrolled. rustc unrolls it four
   times, advances the addresses by adding a constant, and folds the
   loads into the multiplies. Which of these differences accounts for
   how much of the 1.94 was not measured.

4. **Calls: `spectral` and `tak`.** Tamp does not inline: `spectral` calls
   its matrix-element function 40 million times, where rustc inlines it.
   Every Tamp call also checks the stack budget. On `tak`, rustc's own
   checked build is 2.84 times slower than its unchecked one, which
   suggests that rustc transforms the recursion when it can ignore
   overflow; this was not examined further.

5. **Range analysis, in code not written for it.** It removes every check
   in `matmul` and nearly all in `lcs`, but few where values come from
   parameters (`spectral`'s and `hashprobe`'s functions) or from array
   contents (`heapsort`'s indices). One gap is an analysis weakness rather
   than unknowable values: a right shift by a constant is not bounded, so
   `u8(x >> 56)` in `crc32`, `u8(x >> 62)` in `lcs` and the hash index
   `(k *% c) >> 51` in `hashprobe` keep their checks although their
   ranges follow from the shift. (Fixed since; see below.)

## Follow-up: shifts

Range analysis now bounds `<<` and `>>` by their operand and amount
([experiment, part 3](../experiments/range-analysis/README.md#part-3-shifts-by-known-amounts)).
Check sites proven unnecessary afterwards (proven / all; changed rows in
bold):

| program | overflow `+ - *` | array bounds | integer conversions |
|---|---|---|---|
| bsearch | 3 / 5 | 2 / 3 | 1 / 1 |
| **crc32** | 0 / 0 | 4 / 4 | **2 / 2** |
| **hashprobe** | **1 / 3** | **2 / 5** | 0 / 0 |
| **heapsort** | 4 / 19 | 8 / 24 | **1 / 1** |
| **lcs** | 6 / 7 | 13 / 13 | **2 / 2** |
| mandel | 0 / 2 | 0 / 0 | 0 / 0 |
| matmul | 19 / 19 | 8 / 8 | 0 / 0 |
| spectral | 0 / 6 | 12 / 12 | 0 / 0 |
| tak | 2 / 5 | 0 / 0 | 0 / 0 |

Only `hashprobe`'s new proofs are in its timed loop; it became 2-5%
faster (old against new compiler, at six code placements). The run 1
table above was not repeated.

## Run 2 (2026-12-14, commit b93146b): after inlining

Small functions that make no calls are now inlined (decision 0013;
[experiment](../experiments/inlining/README.md)). Same machine and
command. Data:
[results/2026-12-14-windows-b93146b.csv](results/2026-12-14-windows-b93146b.csv),
[summary](results/2026-12-14-windows-b93146b.md).

| program | tamp (s) | rust unchecked (s) | rust checked (s) | tamp / rust unchecked, run 2 | run 1 |
|---|---|---|---|---|---|
| crc32 | 0.250 | 0.255 | 0.251 | 0.98 | 1.00 |
| spectral | 0.104 | 0.102 | 0.107 | **1.02** | 1.78 |
| mandel | 0.198 | 0.187 | 0.186 | 1.06 | 1.07 |
| bsearch | 0.250 | 0.221 | 0.227 | 1.13 | 1.14 |
| hashprobe | 0.159 | 0.141 | 0.139 | **1.13** | 1.35 |
| lcs | 0.251 | 0.203 | 0.208 | 1.23 | 1.20 |
| heapsort | 0.179 | 0.139 | 0.140 | 1.29 | 1.38 |
| matmul | 0.222 | 0.127 | 0.125 | 1.75 | 1.94 |
| tak | 0.204 | 0.058 | 0.139 | 3.51 | 4.33 |

The whole run was slower than run 1: Rust's own times rose by 7-33%, Tamp's
by 0-10% on the programs inlining does not speed up. Ratios are therefore
compared rather than seconds, and changes of about 10% in them, such as
`matmul` (no calls, no change to its code) and `tak` (recursive, not
inlined), come from the Rust times moving between runs rather than from
Tamp. The changes attributable to inlining are `spectral`, now level with
rustc, and `hashprobe`. Tamp is 0.98-1.75 times rustc on the eight loop
programs; the remaining gaps are `matmul`'s inner loop, and `tak`, where
calls cannot be inlined.

Check sites proven unnecessary are now 24 / 30 overflow checks in
`spectral` and 4 / 6 overflow and 11 / 11 bounds checks in `hashprobe`; the
checks not proven there belong to the original functions, which are still
compiled though no longer called. The other programs are unchanged.

## Run 3 (2026-12-15, commit e61e422): after loop rotation

Loops now test their condition at the bottom, and Cranelift sees
loop-invariant values (decision 0014;
[experiment](../experiments/loop-rotation/README.md)). Same machine and
command. Data:
[results/2026-12-15-windows-e61e422.csv](results/2026-12-15-windows-e61e422.csv),
[summary](results/2026-12-15-windows-e61e422.md).

| program | tamp (s) | rust unchecked (s) | rust checked (s) | tamp / rust unchecked, run 3 | run 2 |
|---|---|---|---|---|---|
| crc32 | 0.222 | 0.223 | 0.223 | 0.99 | 0.98 |
| spectral | 0.076 | 0.074 | 0.078 | 1.02 | 1.02 |
| bsearch | 0.203 | 0.191 | 0.196 | 1.06 | 1.13 |
| mandel | 0.169 | 0.159 | 0.160 | 1.06 | 1.06 |
| lcs | 0.194 | 0.178 | 0.183 | **1.09** | 1.23 |
| hashprobe | 0.131 | 0.115 | 0.114 | 1.14 | 1.13 |
| matmul | 0.117 | 0.095 | 0.099 | **1.23** | 1.75 |
| heapsort | 0.151 | 0.113 | 0.113 | 1.34 | 1.29 |
| tak | 0.180 | 0.033 | 0.114 | 5.48 | 3.51 |

This whole run was faster than run 2: the median times of the two Rust
variants fell by 11-27% on the programs other than `tak`, and Tamp's by
11-27% on `crc32`, `mandel` and `spectral`, whose code the change leaves
as it was (within 1% in the experiment's interleaved A/B). Ratios are
again what is compared. `matmul` went from 1.75 to 1.23 times rustc, and
`lcs` from 1.23 to 1.09, in line with the experiment (0.60 and 0.88 of the
previous Tamp time). `tak` is recursive and unaffected; its ratio rose
because rustc's unchecked build ran 43% faster than in run 2 against
12-18% for Tamp and rustc's checked build, a swing in one Rust time of the
kind noted under run 2. `heapsort` moved from 1.29 to 1.34; the
experiment measured it 2.5% faster than before the change.

Tamp is now 0.99-1.34 times rustc on the eight loop programs. Check sites
proven unnecessary are as in run 2 except that `hashprobe` (15 / 15
bounds) and `heapsort` (8 / 23 overflow) count the copies of rotated loop
conditions, which range analysis proves as it did the originals.

## Run 4 (2026-12-17, commit ea8ad3c): after tail calls and grouped stack checks

A function's call to itself as its last action is now a jump, and native
code checks the stack budget once per block of calls (decision 0015;
[experiment](../experiments/tail-calls/README.md)). Same machine and
command. Data:
[results/2026-12-17-windows-ea8ad3c.csv](results/2026-12-17-windows-ea8ad3c.csv),
[summary](results/2026-12-17-windows-ea8ad3c.md). The summary's
"uncommitted changes" is the change to `tak.rs` below, recorded with this
run.

**The Rust `tak` was wrong in runs 1-3.** Only the loop's inputs went
through `black_box`, so rustc without overflow checks could prove `tak`
pure and, as its assembly shows, called it twice (once for each value of
`a + (i % 2)`) instead of 20 times; with overflow checks it could not,
which is where `rust checked / unchecked` of 2.8-4.3 came from. `tak.rs`
now passes each first argument through `black_box`. rustc's unchecked
`tak` went from 0.033 s to 0.134 s and is now level with the checked one
(1.00), and `tak`'s ratios of runs 1-3 (4.33, 3.51, 5.48) overstated the
gap. The other programs' Rust code is unchanged.

| program | tamp (s) | rust unchecked (s) | rust checked (s) | tamp / rust unchecked, run 4 | run 3 |
|---|---|---|---|---|---|
| crc32 | 0.233 | 0.236 | 0.234 | 0.99 | 0.99 |
| spectral | 0.083 | 0.082 | 0.087 | 1.02 | 1.02 |
| mandel | 0.174 | 0.166 | 0.165 | 1.05 | 1.06 |
| bsearch | 0.213 | 0.200 | 0.205 | 1.06 | 1.06 |
| lcs | 0.198 | 0.181 | 0.188 | 1.09 | 1.09 |
| hashprobe | 0.135 | 0.122 | 0.120 | 1.10 | 1.14 |
| matmul | 0.123 | 0.103 | 0.103 | 1.19 | 1.23 |
| heapsort | 0.157 | 0.118 | 0.120 | 1.33 | 1.34 |
| tak | 0.185 | 0.134 | 0.134 | **1.39** | (5.48, old Rust) |

`tak`'s times shifted during the run for all three variants together:
runs 0-3 took 0.185-0.192 s (Tamp) and 0.134-0.151 s (Rust), runs 4-6
0.147-0.166 s and 0.117-0.120 s. Within each run Tamp is 1.23-1.41 times
rustc. The experiment measured Tamp's `tak` at 0.149 s, the fast end of
this range. The eight loop programs moved by 0-4% in ratio, as expected
from a change that leaves their loops alone.

Tamp is 0.99-1.33 times rustc on the eight loop programs and 1.39 on
`tak`. Check sites proven unnecessary are as in run 3.

## Threats to validity

- Nine programs, written by the experimenter, small and single-file; the
  Rust versions are as close to the Tamp ones as the languages allow, not
  idiomatic Rust (for example index loops instead of iterators).
- One machine and one run. Benchmark 0's runs on the same machine showed
  whole-run shifts of several percent, and up to 13% from code placement
  alone (benchmark 0, experiments/range-analysis): ratios near 1 are not
  distinguishable from such effects.
- Wall time of the whole process, including start-up, which is a few
  milliseconds against run times of 0.04-0.23 s; it matters most for the
  fastest Rust builds.
- The static check counts weigh a check in set-up code the same as one in
  a hot loop.
