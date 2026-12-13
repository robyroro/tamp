# Roadmap

Milestones are ordered; each ends with its tests passing in CI.

| milestone | content | status |
|---|---|---|
| 0. Research | prior art, naming search, tokenization study 0 | done (more tokenizers pending) |
| 1. Front end | lexer, parser, canonical printer, diagnostics | done |
| 2. Semantics | name resolution, type checking, typed HIR | done |
| 3. IR | lowering, verifier, reference interpreter | done |
| 4. Native code | Cranelift backend, generated runtime, linking | done; tested in CI on Linux (x86-64), macOS (arm64) and Windows (x86-64) |
| 5. Testing | golden programs, reject corpus, differential testing, determinism | done; fuzzing of the parser with a coverage-guided fuzzer is pending |
| 6. Tooling | `tamp` CLI, JSON diagnostics | done; structural representation (ADR 0008) pending |
| 7. Publication | name, license, public repository, CI running | done: Tamp, MIT OR Apache-2.0, github.com/robyroro/tamp, CI green |
| 8. 0.1.0 | criteria below | not started |

## Before 0.1.0

- Tokenization study repeated with at least two more tokenizer families.
- A first generation-accuracy experiment (research question 2).
- Cheaper overflow checks on values range analysis cannot bound
  (accumulators, array elements): benchmark 0's `sumsq` still spends 17%
  on one accumulator check, `dot_i32` 30% on array-element arithmetic.
  Done so far: narrow checks at their own width, and removing checks that
  range analysis proves cannot fail
  (research/benchmarks/experiments/range-analysis); a different multiply
  lowering did not help (experiments/mul64-fast-path).

## Later

Structs, slices or references (with a new memory-model record), strings,
modules, a foreign-function interface, comment-preserving formatting,
stable node ids and structural patches, an LLVM backend as a second
consumer of the IR.
