# 0015: Self tail calls as loops, and grouped stack checks

Status: accepted (2026-12-17)

## Context

Benchmark 1 found Tamp 3.5-5.5 times slower than rustc without overflow
checks on `tak`, which does nothing but call itself. Inlining (decision
0013) never applies to recursive functions. Every native call also checks
the stack budget (SPECIFICATION.md §6.7) before it is made, so `tak`'s
`tak(tak(..), tak(..), tak(..))` checks four times in one block, although
the stack pointer does not move within a function body. The outer call's
result is `tak`'s own, so it needs no frame of its own.

## Decision

At the default optimization level, after inlining and before loop
rotation, an IR pass (`crates/tamp-ir/src/tailcalls.rs`) turns each call a
function makes to itself as its last action into a jump. The call must be
the last instruction of its block, or be followed only by storing its
result to a local that the next block returns; its result must not be
used otherwise. All parameters must be scalars. The function's entry
copies the parameters into fresh locals that the body reads instead; a
tail call stores its arguments into those locals and jumps back to the
start of the body. Calls to other functions, including mutual recursion,
are left as they are.

Native code checks the stack budget once per block that makes calls,
before the first of them, for the largest frame among them, instead of
before every call.

## Consequences

- The arguments are evaluated as before and in the same order, so output
  and traps are unchanged, including traps in the arguments of the last
  round. Unit tests interpret each program before and after the pass and
  after the rest of the pipeline; golden and differential tests compare
  native code with `-O0` and with the interpreter, which runs the
  transformed IR.
- Tail recursion no longer uses stack: a recursion that trapped with
  `stack_overflow` (native) or reached the call-depth limit (interpreter)
  may now finish. An infinite tail recursion becomes an infinite loop,
  stopped only by another trap, the interpreter's fuel limit, or not at
  all; `-O0` still traps. SPECIFICATION.md §6.7 allows both: how deep a
  recursion can go already depended on the optimization level.
- A grouped check can trap before effects of the code between the calls
  of its block: in `print(1); let a=s(); print(a); print(g())`, where `g`'s
  frame is too large, neither `s()` nor the second `print` runs. §6.7 now
  says so. Checks are not moved across branches, so whether a call is
  reached still decides whether its frame is checked.
- Measured effect (research/benchmarks/experiments/tail-calls): `tak` 20%
  faster, about a quarter of it from the grouped checks; `fib`, which has
  no tail call, 6-8% faster from the grouped checks alone; no other
  program of benchmarks 0 and 1 changes by more than 1%.

## Alternatives

- General tail calls (to other functions) through Cranelift's `tail`
  calling convention: would also cover mutual recursion, but changes the
  calling convention of every function that may be called that way.
- Hoisting the stack check to the function entry: one check per call made,
  but it would trap in functions whose calls a branch skips.
