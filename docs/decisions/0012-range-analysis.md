# 0012: Removing run-time checks proven unnecessary

Status: accepted (2026-12-13)

## Context

Checked integer arithmetic (decision 0004) costs time in arithmetic-dense
loops: 39% on benchmark 0's `i64` multiply-add kernel, three checks per
iteration. A cheaper multiply check did not help
(research/benchmarks/experiments/mul64-fast-path). Many checks guard
values that are bounded by the program itself, such as a loop counter
`i = i + 1` under `while i < 200000000`.

The same holds for array bounds checks (`a[i]` under `for i in 0..len`)
and for integer conversions of values known to fit.

Removing a check is only acceptable if it can never change behaviour: an
operation whose check is removed must not be able to fail it.

## Decision

After lowering, a forward interval analysis (`crates/tamp-ir/src/ranges.rs`)
computes, for each integer scalar local at each block entry, an interval
that contains every value the local can hold there. Checked `+ - *` whose
exact result interval fits the type become `add.proven`, `sub.proven`,
`mul.proven`; array loads and stores whose index interval lies in
`0..len`, and integer-to-integer conversions whose source interval fits
the target, are marked `proven`. Native code emits proven operations
without their check.

Soundness rules:

- Values the analysis does not model (parameters, call results, array
  elements, conversions from floats, most bitwise results other than
  shifts) get their type's full range. Locals other than parameters also
  start at the full range.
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
- Running totals (added 2026-12-13). Widening alone sends a total such as
  `s = s + t` to its type's limit. A second pass bounds it by the loop's
  trip count when:
  - the loop (the blocks on a cycle through its head `h`) is entered only
    through `h`;
  - it has a counter: a local that the loop changes only by adding a
    positive constant without wrapping, with one such addition on every
    cycle through `h` (an addition in `h` itself is on all of them, as in
    a rotated loop, decision 0014);
  - `s` is changed in the loop only by `s = s ± t`, is read nowhere else
    in the loop, and each such place is on no cycle that avoids `h`.

  Between two runs of such a place, control passes `h` and so the
  counter grows; a place whose block sees the counter in `lo..=hi` runs at
  most `hi - lo + 1` times. Then `s` stays within its value on entry plus
  that many steps of `t`'s interval. Because nothing else in the loop
  reads `s`, the intervals of the steps do not depend on it. The bound
  holds at every block of the loop and is intersected with the entry
  states in a second fixpoint; the increments themselves are proven when
  it fits the type.

The language does not change: an operation is marked only if it cannot
trap, so the program's behaviour is the same with or without the pass.

## Verification

The reference interpreter still checks proven operations. If one would
fail its check, it stops with `TAMP-E9903` (an internal compiler error)
instead of a trap. Every interpreter run, including the golden tests and every
differential test, therefore checks the proofs made for the paths it
executes. Unit tests cover bounds at each type's limit, stores between a
comparison and its branch, loops counting down, nested and with
unknown steps, indices one past either end, signed and unsigned
conversions, shifts by amounts just large enough or one too small, and
running totals that end exactly on, or one step past, their type's limit; golden tests check the results at the limits in
native code at both optimization levels. A differential generator
(`native_range_code_agrees_with_the_interpreter`) produces running totals,
loop indices and shifted values that land just inside, on, or just past
their limits.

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
- Running totals are proven only in the innermost loop that changes
  them, and only when their steps are bounded. Arithmetic on array
  elements and call results stays checked.
- A wrong proof in native code would turn a trap into silent wraparound;
  the interpreter check above is the safeguard, and it only covers
  executed paths.
