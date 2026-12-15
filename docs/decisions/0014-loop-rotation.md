# 0014: Loop rotation

Status: accepted (2026-12-15)

## Context

Lowering puts a loop's test at the top: a header block evaluates the
condition and branches into the body or out, and the body jumps back to
the header. Every iteration takes two branches. On `matmul` this made
native code about twice as slow per iteration as rustc's, and very
sensitive to where the loop landed in memory
(research/benchmarks/experiments/loop-rotation).

## Decision

At the default optimization level, after inlining and before range
analysis, an IR pass (`crates/tamp-ir/src/loops.rs`) copies the header of
each loop into every block that closes the loop (a back edge, found by a
depth-first search), when the header is one block of at most 16
instructions ending in a branch. The copy tests the condition at the bottom
and branches straight back into the body; the original header runs once,
on entry. Conditions spanning several blocks (`&&`, `||`, `if`
expressions) are not rotated.

Native code also seals each Cranelift block as soon as its last incoming
edge has been emitted, so cranelift-frontend removes block parameters that
only pass a value around a loop unchanged.

## Consequences

- The condition is evaluated as often and at the same points as before,
  so output and traps are unchanged even when it prints or traps.
- Range analysis sees the loop's head move to the body. It needed one
  change: a counter incremented in the head itself bounds running totals,
  since every cycle through the head runs it (decision 0012). Its unit
  tests run on both shapes and must prove the same operations.
- Copied conditions are code growth bounded by the header size.
- `-O0` does not rotate, so `run` and `run -O0` compare the two shapes.
- Measured effect: `matmul` 17-41% faster depending on code placement,
  `sieve` 25%, `dot_i32_wrap` 29%. `sumsq` is 3% slower at the benchmarked
  placement and 5% slower unpadded in the placement test, but 1-3% faster
  at the other five placements; no other program is slower by more than
  0.5%.

## Alternatives

- Rotating in lowering: simpler, but then `-O0` and default builds would
  share the transformed IR, and no test would compare the two shapes.
- Unrolling: measured on a hand-written `matmul` to add little once the
  loop is rotated; not adopted.
