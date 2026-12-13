# Benchmark 0: cost of checked arithmetic

(Benchmark 1, a broader set of nine programs against Rust, is in
[b1/](b1/README.md).)

## Question

Research question 4: what does Tamp's always-on overflow checking cost in
native code? Secondary: how does Cranelift-generated Tamp code compare with
the same programs compiled by rustc (LLVM)?

## Method

Five small programs in [programs/](programs/), each in four builds:

| variant | build |
|---|---|
| `tamp_checked` | `<p>.tamp` with `tamp build` (default optimization): checked `+ - *` |
| `tamp_wrapping` | `<p>_wrap.tamp`: the same program with `+% -% *%` |
| `rust_unchecked` | `<p>.rs`, `rustc -C opt-level=3 -C overflow-checks=off` |
| `rust_checked` | `<p>.rs`, `rustc -C opt-level=3 -C overflow-checks=on` |

| program | exercises |
|---|---|
| `collatz` | `i64` multiply, add, division and remainder by constants, data-dependent loop |
| `sumsq` | one hot loop of `i64` multiply, remainder and add |
| `sieve` | `bool` array writes with bounds checks, `i64` add |
| `fib` | about 48 million recursive calls (call overhead and the per-call stack check) |
| `dot_i32` | `i32` multiply-add over arrays, the narrow-type case where Tamp widens to check |

The two Tamp variants differ only in overflow checks: bounds, division and
conversion checks are in both, since the language cannot turn them off. The
Rust programs are written to do the same work: `std::hint::black_box` stops
LLVM from hoisting the repeated sieve and dot-product rounds out of their
loops, which Cranelift would not do.

[run.py](run.py) builds all variants, checks that they print identical
output, runs each once as a warm-up and then `--runs` times, interleaving
variants round-robin, and records whole-process wall time. It writes every
measurement to `results/<date>-<os>-<commit>.csv` and a summary with the
machine, toolchain and commit to `results/<date>-<os>-<commit>.md`.

```
cargo build --release
python -I research/benchmarks/run.py --runs 7
```

## Run 1 (2026-12-13, commit b62c156)

One machine: AMD Ryzen 5 3600 (6 cores, 12 threads), Windows 11, Tamp at
commit `b62c156`, rustc 1.97.1. Seven timed runs per variant after a
warm-up. Full data: [results/2026-12-13-windows-b62c156.csv](results/2026-12-13-windows-b62c156.csv);
summary: [results/2026-12-13-windows-b62c156.md](results/2026-12-13-windows-b62c156.md).

Median seconds (min-max):

| program | tamp_checked | tamp_wrapping | rust_unchecked | rust_checked |
|---|---|---|---|---|
| collatz | 0.562 (0.557-0.588) | 0.571 (0.567-0.599) | 0.312 (0.311-0.314) | 0.474 (0.473-0.524) |
| sumsq | 0.297 (0.295-0.314) | 0.214 (0.212-0.215) | 0.176 (0.175-0.177) | 0.193 (0.190-0.195) |
| sieve | 0.720 (0.718-0.722) | 0.715 (0.711-0.724) | 0.340 (0.338-0.342) | 0.460 (0.455-0.464) |
| fib | 0.123 (0.123-0.125) | 0.125 (0.124-0.126) | 0.074 (0.073-0.075) | 0.098 (0.097-0.100) |
| dot_i32 | 0.253 (0.253-0.255) | 0.121 (0.120-0.122) | 0.047 (0.046-0.047) | 0.079 (0.078-0.083) |

Ratios of medians:

| program | Tamp checked / wrapping | Rust checked / unchecked | Tamp wrapping / Rust unchecked |
|---|---|---|---|
| collatz | 0.98 | 1.52 | 1.83 |
| sumsq | 1.39 | 1.10 | 1.22 |
| sieve | 1.01 | 1.35 | 2.10 |
| fib | 0.99 | 1.33 | 1.69 |
| dot_i32 | 2.09 | 1.68 | 2.57 |

## Observations from run 1

1. **Overflow checks cost nothing measurable in three of five kernels**
   (collatz, sieve, fib: within 2%, inside the run-to-run range), where the
   loops are dominated by division, memory access or calls.
2. **They cost 39% in `sumsq`**, a loop that is almost only `i64`
   multiply-add, and **109% in `dot_i32`**. `dot_i32` is the narrow-type
   case: for types narrower than 64 bits the backend widens both operands
   to `i64`, operates, and range-checks the result, while 64-bit operations
   use the processor's overflow flag (`crates/tamp-codegen/src/emit.rs`,
   `checked_arith`). This is the clearest optimization target found; the
   next step is to try Cranelift's overflow instructions on 32-bit operands
   directly and measure again.
3. Rust's own overflow checks cost 10-68% on the same kernels, so the order
   of magnitude is comparable; Tamp's checks are cheaper than Rust's where
   Tamp is already slower for other reasons, and dearer in the
   arithmetic-dense kernels.
4. **Without overflow checks, Tamp code is 1.2-2.6x slower than rustc
   `-O3`** on these kernels. This is the expected cost of Cranelift's
   simpler optimizer (no vectorization, less loop optimization) plus
   Tamp's bounds checks and the per-call stack check, which this benchmark
   does not separate.

## Run 2 (2026-12-13, commit d635e6a): narrow overflow checks

Following observation 2, commit `d635e6a` checks 8-, 16- and 32-bit
`+ - *` with Cranelift's overflow instructions at the operand's own width
instead of widening to 64 bits. Same machine, same day, same harness.
Data: [results/2026-12-13-windows-d635e6a.csv](results/2026-12-13-windows-d635e6a.csv);
summary: [results/2026-12-13-windows-d635e6a.md](results/2026-12-13-windows-d635e6a.md).

| program | tamp_checked, run 1 → run 2 | checked / wrapping, run 1 → run 2 |
|---|---|---|
| collatz | 0.562 → 0.563 | 0.98 → 0.99 |
| sumsq | 0.297 → 0.301 | 1.39 → 1.39 |
| sieve | 0.720 → 0.726 | 1.01 → 1.01 |
| fib | 0.123 → 0.126 | 0.99 → 0.99 |
| dot_i32 | **0.253 → 0.150** | **2.09 → 1.24** |

The `i32` kernel's checked build got 41% faster, and its overflow-check
overhead fell from 109% to 24% (Rust's own checks: 68% on the same
kernel). The `i64` kernels do not use the changed code and moved by 0-2%,
which is the size of the run-to-run variation. The remaining 39% in
`sumsq` is with 64-bit overflow-flag checks already, three per iteration;
reducing it would need the checks themselves to be cheaper (for example
fewer branches), which this change does not address.

These are measurements of five kernels on one machine, not a general
performance claim.

## Run 3 (2026-12-13, commit 69708ad): range analysis

Commit `69708ad` removes overflow checks that range analysis proves cannot
fail ([decision 0012](../../docs/decisions/0012-range-analysis.md)).
Data: [results/2026-12-13-windows-69708ad.csv](results/2026-12-13-windows-69708ad.csv);
summary: [results/2026-12-13-windows-69708ad.md](results/2026-12-13-windows-69708ad.md).

| program | checked / wrapping, run 2 → run 3 |
|---|---|
| collatz | 0.99 → 0.97 |
| sumsq | **1.39 → 1.17** |
| sieve | 1.01 → 1.06 |
| fib | 0.99 → 1.00 |
| dot_i32 | 1.24 → 1.30 |

The machine was faster overall in this run, including for builds the
change does not affect (`fib` wrapping 0.126 → 0.105 s). Ratios from
different runs therefore move by several percent without any change to the
code they measure. The direct comparison of the compilers before and after,
interleaved in one session, is in
[experiments/range-analysis](experiments/range-analysis/README.md):
`sumsq` 17% faster, the other programs unchanged within 1% or within a
code-placement effect.

## Run 4 (2026-12-13, commit de098d3): bounds checks and running totals

Commit `de098d3` also removes array bounds checks, conversion checks and
running-total overflow checks that range analysis proves cannot fail.
Data: [results/2026-12-13-windows-de098d3.csv](results/2026-12-13-windows-de098d3.csv);
summary: [results/2026-12-13-windows-de098d3.md](results/2026-12-13-windows-de098d3.md).

| program | checked / wrapping, run 2 → run 3 → run 4 |
|---|---|
| collatz | 0.99 → 0.97 → 0.97 |
| sumsq | 1.39 → 1.17 → **0.99** |
| sieve | 1.01 → 1.06 → 1.00 |
| fib | 0.99 → 1.00 → 1.04 |
| dot_i32 | 1.24 → 1.30 → **1.00** |

In this run the checked build of every kernel is within 4% of the
wrapping one. The machine was slower overall than in run 3, including for
the Rust builds, which no Tamp change affects (`dot_i32` rust_unchecked
0.029 → 0.051 s); absolute times from different runs are not comparable,
which is why the before/after comparisons are made in one interleaved
session ([experiments/range-analysis](experiments/range-analysis/README.md),
part 2: checked `sumsq` 14% and `dot_i32` 16% faster).

What remains in `dot_i32`'s hot loop are the two checks on array element
arithmetic, which cannot be removed without knowing the elements; in this
run they cost no measurable time. Tamp's wrapping builds are still
1.2-2.4 times slower than `rustc -O3` without checks on these kernels.

## Follow-up experiments

- [experiments/mul64-fast-path](experiments/mul64-fast-path/README.md):
  splits `sumsq`'s 39% between the add checks (14%) and the multiply check
  (19%) and tries a 32-bit fast path for checked `i64` multiplication. Not
  adopted: no gain, and 8% slower when only the multiply is checked.
- [experiments/range-analysis](experiments/range-analysis/README.md):
  before/after comparisons of the range analysis and its extension to
  bounds checks and running totals, and tests showing that two 4.5-5%
  differences on `sieve` are code-placement effects. Adopted.

## Threats to validity

- Five small kernels, written by the experimenter; they are not
  representative programs, and the overhead of checks depends heavily on
  how arithmetic-dense the hot loop is.
- One machine, not isolated from other load; variance is reported as the
  min-max range of the runs. Laptop power management and turbo behaviour
  are not controlled.
- Process wall time includes process start-up (a few milliseconds), which
  is small next to the run times here but not zero.
- The Rust comparison mixes two differences, the backend (LLVM vs
  Cranelift) and the languages' own semantics, and Rust's bounds checks
  can be removed by LLVM where it proves them redundant. It gives context,
  not a like-for-like compiler comparison.
- The wrapping variants are written by hand; they compute the same results
  only because the inputs do not overflow, which the harness checks by
  comparing outputs.
