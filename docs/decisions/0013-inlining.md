# 0013: Inlining small leaf functions

Status: accepted (2026-12-14)

## Context

Benchmark 1 found Tamp 1.78 times slower than rustc on `spectral`, which
calls a small function 40 million times, and slower on programs that call
small helpers in loops (`hashprobe`). Cranelift does not inline, and every
Tamp call also checks the stack budget (SPECIFICATION.md §6.7). A called
function's checks are also out of reach of range analysis (decision 0012),
which knows nothing about parameter values.

## Decision

Before range analysis, an IR pass (`crates/tamp-ir/src/inline.rs`) replaces
each call to a function that

- makes no calls itself (so recursive functions are never inlined),
- declares no arrays of its own (so frames do not grow by array storage),
- has at most 64 instructions,

by a copy of its body. Rounds repeat until no such call remains, so a
function becomes a candidate once its own calls have been inlined. Scalar
parameters become fresh locals; an array parameter becomes the caller's
array, which is sound because parameters are read-only and the caller
cannot change the array while the callee runs. A one-block callee is
spliced into the calling block; otherwise the block is split and the
callee's blocks are placed between the two halves.

The pass runs at the default optimization level and not at `-O0`, so
`tamp run` and `tamp run -O0` compare inlined and non-inlined code. `tamp
interp` runs the inlined IR, so it also checks the range proofs made on
inlined code.

## Consequences

- Inlining changes no output and no trap: the copied instructions run in
  the same order. Differential and golden tests compare inlined native code
  with the interpreter and with `-O0` native code.
- Frame sizes change, so the recursion depth at which native code traps
  with `stack_overflow` differs between optimization levels, as §6.7
  already allows.
- Inlined code is analysed with the caller's values: in `spectral` every
  check in the four inlined copies of the matrix-element function is
  proven unnecessary.
- The original functions are still compiled even when every call to them
  has been inlined.
- Measured effect: research/benchmarks/experiments/inlining.

## Alternatives

- Inlining in Cranelift: not available in the version used.
- A size limit relative to the caller, or inlining non-leaf functions:
  more code growth for cases not seen in the benchmarks yet.
