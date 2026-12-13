# IR

The IR is the contract between the front end and the two execution engines.
`tamp emit-ir file.tamp` prints it.

```
fn main() {
  locals l0:i64
b0:
  t0 = const.i64 1
  store l0 t0
  t1 = load l0
  t2 = const.i64 2
  t3 = add.i64 t1 t2
  print.i64 t3
  ret
}
```

## Structure

- A **module** is a list of functions and an optional entry function.
- A **function** has `param_count` parameters, an optional scalar return
  type, a list of **locals**, a list of **temporaries** and a list of
  **blocks**. Block 0 is the entry.
- **Locals** are typed storage slots, scalar or fixed-size array, that live
  for one call. The first `param_count` locals are the parameters. Locals
  start zeroed.
- **Temporaries** are SSA values. Each is defined by exactly one instruction
  and used only after it **in the same block**. All dataflow across blocks
  goes through locals.
- A **block** is a list of instructions and one terminator: `jump`,
  `branch` (on a `bool` temporary), `ret` or `unreachable`.

Block-local temporaries make the dominance check trivial and the interpreter
simple; Cranelift builds cross-block SSA from locals. Lowering evaluates
operands in order, so an operand computed before a later operand that
branches (`x + (if c {1} else {2})`) would be used in the block where the
branches join; a final lowering step (`localize_temps`) carries each such
temporary across in a local.

## Instructions

`const`, `unary` (`neg`, `not`), `binary` (`add sub mul div rem` checked,
`add.wrap sub.wrap mul.wrap`, `add.proven sub.proven mul.proven`,
`and or xor shl shr`), `cmp`, `convert`,
`load`/`store` (scalar locals), `load_elem`/`store_elem` (bounds-checked
array elements), `copy_array`, `fill_array`, `call`, `print`.

`add.proven`, `sub.proven` and `mul.proven` are checked integer operations
that range analysis proved cannot overflow; `load.elem.proven`,
`store.elem.proven` and `convert.proven` are accesses and conversions it
proved cannot fail ([decision 0012](../decisions/0012-range-analysis.md)).
Native code emits them without a check; the interpreter checks them and
reports `TAMP-E9903` if a check would fail.

Arrays are never temporaries. They are passed to calls as `Arg::Array(local)`
and copied with `copy_array`.

## Invariants checked by the verifier

1. Every function has at least one block and no more parameters than
   locals; `main`, if present, has signature `()` or `() -> i32`.
2. Every temporary exists, is defined exactly once in the function, and is
   used only after its definition in the same block.
3. Instruction operand and result types follow the typing rules: binary
   operands have equal types; checked arithmetic is on integers or floats;
   wrapping, proven, bitwise and shift operators are on integers; comparisons
   produce `bool`; ordering comparisons are on numbers; conversions are
   between numeric types; integer constants are within their type's range.
4. `load`/`store` match the local's scalar type; element operations target
   array locals with integer indices and matching element types;
   `copy_array` is between arrays of the same type.
5. Parameters are never written (`store`, `store_elem`, `copy_array`,
   `fill_array`).
6. Calls name an existing function with the right number and types of
   arguments (array arguments must be array locals of the parameter's type),
   and their result type matches the callee's return type.
7. `print` takes an integer or `bool`.
8. Branch targets exist; branch conditions are `bool`; `ret` matches the
   function's return type.

## Not verified

- **Definite initialization.** Lowering writes every local before reading
  it, but the verifier does not check this. Both engines therefore start
  locals zeroed, so a lowering bug here cannot expose uninitialized memory.
- **Termination and stack depth.** Not decidable in general. The
  interpreter bounds both; native code bounds stack use with a budget
  checked before every call and does not bound running time
  (SPECIFICATION.md §6.7).

## Semantics

Instruction semantics are those of SPECIFICATION.md §6. Every check (overflow,
division, shift amount, conversion range, bounds) is part of the instruction
that needs it; there are no separate check instructions, so an optimizer
cannot drop a check without changing the instruction.
