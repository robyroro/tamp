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
