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
- Overflow-check cost on benchmark 0 is now within 4% of wrapping
  arithmetic on all five kernels (narrow checks at their own width; range
  analysis for arithmetic, running totals, bounds and conversions). The
  larger gap is to `rustc -O3` itself (1.2-2.4 times on wrapping builds):
  code generation, not checks. A benchmark set beyond five small kernels
  is needed before more check work.

## Later

Structs, slices or references (with a new memory-model record), strings,
modules, a foreign-function interface, comment-preserving formatting,
stable node ids and structural patches, an LLVM backend as a second
consumer of the IR.
