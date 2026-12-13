# Benchmark 0: cost of checked arithmetic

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
measurement to `results/<date>-<os>.csv` and a summary with the machine,
toolchain and commit to `results/<date>-<os>.md`.

```
cargo build --release
python -I research/benchmarks/run.py --runs 7
```

## Results (2026-12-13)

One machine: AMD Ryzen 5 3600 (6 cores, 12 threads), Windows 11, Tamp at
commit `b62c156`, rustc 1.97.1. Seven timed runs per variant after a
warm-up. Full data: [results/2026-12-13-windows.csv](results/2026-12-13-windows.csv);
summary: [results/2026-12-13-windows.md](results/2026-12-13-windows.md).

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

## Observations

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

These are measurements of five kernels on one machine, not a general
performance claim.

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
