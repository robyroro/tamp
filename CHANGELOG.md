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
- Range analysis removes checks that cannot fail: overflow on `+ - *`,
  including running totals bounded by their loop's trip count, array
  bounds, and integer conversions (benchmark 0, checked builds: `sumsq`
  17% faster, then 14% more with running totals; `dot_i32` 16%). The interpreter still checks them
  and reports `TAMP-E9903` if a proof is wrong.
- The float printer and its tables are included only in executables that
  print a float.
- Benchmark 1: nine programs in Tamp and Rust (floating point, arrays,
  hashing, sorting, dynamic programming, recursion) with a harness that
  also counts the checks range analysis removes.
- Range analysis bounds the results of `<<` and `>>`, which removes checks
  on values narrowed or indexed by a shift.
- Fixed: a value computed before an operand that branches, such as the
  `x` in `x + (if c {1} else {2})` or an operand next to `&&`, made
  lowering produce invalid IR, reported as an internal compiler error
  (TAMP-E9901). The integer differential test generates such programs
  (599 of 800 failed to compile) but counted the same error from both
  engines as agreement; every differential test now requires each program
  to run to its end or to a trap.
- Small functions that make no calls are inlined at the default
  optimization level (decision 0013).
- Loops test their condition at the bottom at the default optimization
  level (loop rotation, decision 0014), and native code lets Cranelift
  see loop-invariant values: `matmul` 17-41% faster, `sieve` 25%.
- A function's call to itself as its last action becomes a jump at the
  default optimization level, so tail recursion needs no stack, and
  native code checks the stack budget once per block of calls instead of
  before every call (decision 0015): `tak` 20% faster, `fib` 6-8%.
- Coverage-guided fuzzing (cargo-fuzz) of the parser, printer and
  diagnostics, and of type checking, lowering and the IR passes against
  the interpreter; CI fuzzes each target for a minute.
- Tokenization study 1: the same corpus on OpenAI (`o200k_base`,
  `cl100k_base`), DeepSeek-V3 and Mistral Nemo tokenizers; Tamp's syntax
  takes 0.64-0.68 of Rust's tokens on all six tokenizers measured. The
  Qwen3 tokenizer reconstructed from GGUF matches its upstream exactly.
- Generation-accuracy pilot: 26 numeric tasks in Tamp, Rust and Python,
  a harness that builds, runs and scores model replies through any
  OpenAI-compatible API and checks that each reply fits the model's
  context, and a script that measures what the grouping rule cost. On
  three local models Tamp is correct 32%, 58% and 85% of the time,
  against 63%, 65% and 85% for Rust.
- Multiplicative operators bind tighter than additive ones: `a+b*c` is
  `a+(b*c)` (decision 0016). Other operator groups still need
  parentheses to mix. `tamp fmt` drops the parentheses this makes
  redundant.
