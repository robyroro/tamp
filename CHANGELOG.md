# Changelog

## Unreleased (0.0.0)

First implementation:

- Lexer, parser and canonical printer for the draft-0 syntax.
- Name resolution and type checking with bidirectional literal typing.
- Block IR with verifier and reference interpreter.
- Native code generation through Cranelift with a generated runtime.
- `tamp` CLI: `check`, `fmt`, `emit-ir`, `build`, `run`, `interp`; human and
  JSON Lines diagnostics.
- Tokenization study 0 on two tokenizer families.
- Licensed under MIT OR Apache-2.0.
- Native stack exhaustion is a `stack_overflow` trap (4 MiB budget checked
  before every call) instead of a crash.
- Overflow checks on 8-, 16- and 32-bit integers use overflow instructions
  at their own width (41% faster on benchmark 0's `i32` kernel).
- `print` accepts `f32` and `f64`: shortest round-trip digits, positional or
  scientific notation, identical in native code and the interpreter.
- Differential testing also generates float programs.
- Range analysis removes overflow checks on `+ - *` that cannot fail
  (benchmark 0: `sumsq` 17% faster). The interpreter still checks them
  and reports `TAMP-E9903` if a proof is wrong.
- The float printer and its tables are included only in executables that
  print a float.
