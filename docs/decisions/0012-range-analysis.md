# 0012: Removing overflow checks proven unnecessary

Status: accepted (2026-12-13)

## Context

Checked integer arithmetic (decision 0004) costs time in arithmetic-dense
loops: 39% on benchmark 0's `i64` multiply-add kernel, three checks per
iteration. A cheaper multiply check did not help
(research/benchmarks/experiments/mul64-fast-path). Many checks guard
values that are bounded by the program itself, such as a loop counter
`i = i + 1` under `while i < 200000000`.

Removing a check is only acceptable if it can never change behaviour: an
operation whose check is removed must not be able to overflow.

## Decision

After lowering, a forward interval analysis (`crates/tamp-ir/src/ranges.rs`)
computes, for each integer scalar local at each block entry, an interval
that contains every value the local can hold there. Checked `+ - *` whose
exact result interval fits the type become `add.proven`, `sub.proven`,
`mul.proven`. Native code emits them without an overflow check.

Soundness rules:

- Values the analysis does not model (parameters, call results, array
  elements, conversions from floats, most bitwise results) get their
  type's full range. Locals other than parameters also start at the full
  range.
- A checked operation's result is limited to its type, because execution
  continues only if it did not trap.
- `branch` on `cmp a b` narrows a local on each edge only when the
  operand was loaded from that local in the same block and the block
  does not store to the local afterwards. Locals cannot be referenced, so
  nothing else can change them.
- Loop heads (targets of depth-first back edges) widen moving bounds,
  after three changes, to the next program constant (or one more or less
  than one) and then to the type limit, so the analysis terminates. If it
  has not converged after 200,000 steps, nothing in the function is
  marked.

The language does not change: an operation is marked only if it cannot
trap, so the program's behaviour is the same with or without the pass.

## Verification

The reference interpreter still checks proven operations. If one would
overflow, it stops with `TAMP-E9903` (an internal compiler error) instead
of a trap. Every interpreter run, including the golden tests and every
differential test, therefore checks the proofs made for the paths it
executes. Unit tests cover bounds at each type's limit, stores between a
comparison and its branch, and loops counting down, nested and with
unknown steps; golden tests check the results at the limits in native
code at both optimization levels.

## Alternatives

- **Relational or symbolic analysis** (for example octagons, or tracking
  `i < n` for an unknown `n`): proves more, but is much harder to make
  sound and to keep small. Intervals over locals cover loop counters and
  guarded arithmetic, which are the common cases.
- **Leaving the work to Cranelift**: Cranelift does not remove overflow
  checks based on ranges.
- **Loop versioning** (one checked copy, one unchecked copy chosen by a
  test before the loop): handles unknown bounds but duplicates code; not
  needed yet.

## Consequences

- `emit-ir` shows which operations were proven.
- Accumulators that grow with the iteration count (`s = s + ...`) stay
  checked, as do operations on array elements and call results.
- A wrong proof in native code would turn a trap into silent wraparound;
  the interpreter check above is the safeguard, and it only covers
  executed paths.
