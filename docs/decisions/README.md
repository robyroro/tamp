# Architecture decision records

Each record states a decision, its context, the options considered and the
consequences. Records are not edited after acceptance except to mark them
superseded; a changed decision gets a new record.

| # | decision | status |
|---|---|---|
| [0001](0001-rust-workspace.md) | Implement the compiler in Rust as a Cargo workspace | accepted |
| [0002](0002-cranelift-backend.md) | Use Cranelift, not LLVM, for native code | accepted |
| [0003](0003-surface-syntax.md) | Compact keyword-and-infix surface syntax | accepted (provisional); grouping partly superseded by 0016 |
| [0004](0004-checked-arithmetic-and-traps.md) | Checked integer arithmetic; traps end the program | accepted |
| [0005](0005-block-local-ssa-ir.md) | IR with locals and block-local SSA temporaries | accepted |
| [0006](0006-diagnostics-format.md) | Stable codes and JSON Lines diagnostics | accepted |
| [0007](0007-memory-model-v0.md) | Memory model v0: scalars and value arrays only | accepted |
| [0008](0008-structural-representation.md) | Structural representation and patches | proposed |
| [0009](0009-licensing.md) | License: MIT OR Apache-2.0 | accepted |
| [0010](0010-name.md) | Name the language Tamp | accepted |
| [0011](0011-float-output-format.md) | Float output format | accepted |
| [0012](0012-range-analysis.md) | Removing run-time checks proven unnecessary | accepted |
| [0013](0013-inlining.md) | Inlining small leaf functions | accepted |
| [0014](0014-loop-rotation.md) | Loop rotation | accepted |
| [0015](0015-tail-calls-and-grouped-stack-checks.md) | Self tail calls as loops, and grouped stack checks | accepted |
| [0016](0016-multiplicative-precedence.md) | Multiplicative operators bind tighter than additive ones | accepted |
