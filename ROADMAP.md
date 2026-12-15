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
- Code generation, guided by benchmark 1 (run 2: Tamp 0.98-1.75 times
  rustc without checks on eight loop programs, 3.51 on recursive calls):
  loop rotation brought `matmul` from 1.75 to 1.23 (run 3, decision
  0014); next, the cost of calls that cannot be inlined (`tak`). Overflow checks
  themselves are within 4% of wrapping arithmetic on benchmark 0.

## Later

Structs, slices or references (with a new memory-model record), strings,
modules, a foreign-function interface, comment-preserving formatting,
stable node ids and structural patches, an LLVM backend as a second
consumer of the IR.
