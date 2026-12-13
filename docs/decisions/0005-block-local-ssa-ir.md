# 0005: IR with locals and block-local SSA temporaries

Status: accepted

## Options

1. Full SSA with block parameters or phi nodes.
2. A tree IR close to the HIR.
3. Basic blocks over mutable locals, with SSA temporaries confined to one
   block.

## Decision

Option 3. Values flow across blocks only through locals; within a block,
temporaries are single-assignment and used after definition. Cranelift's
`Variable` support builds full SSA in the backend.

## Consequences

- The verifier's dominance check is a linear scan of each block.
- The interpreter is a straightforward loop with no phi resolution.
- Optimizations that need cross-block SSA are left to Cranelift.
- Definite initialization of locals is not verified; locals start zeroed in
  both engines instead (docs/architecture/ir.md).
