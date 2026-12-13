# Roadmap

Milestones are ordered; each ends with its tests passing in CI.

| milestone | content | status |
|---|---|---|
| 0. Research | prior art, naming search, tokenization study 0 | done (more tokenizers pending) |
| 1. Front end | lexer, parser, canonical printer, diagnostics | done |
| 2. Semantics | name resolution, type checking, typed HIR | done |
| 3. IR | lowering, verifier, reference interpreter | done |
| 4. Native code | Cranelift backend, generated runtime, linking | done on Windows; Linux and macOS not yet run |
| 5. Testing | golden programs, reject corpus, differential testing, determinism | done; fuzzing of the parser with a coverage-guided fuzzer is pending |
| 6. Tooling | `tamp` CLI, JSON diagnostics | done; structural representation (ADR 0008) pending |
| 7. Publication | name, license, public repository, CI running | blocked on maintainer decisions |
| 8. 0.1.0 | criteria below | not started |

## Before 0.1.0

- A public name and a license chosen by the maintainer.
- CI green on Linux, macOS and Windows.
- Tokenization study repeated with at least two more tokenizer families.
- A first generation-accuracy experiment (research question 2).
- Float printing with a specified, engine-independent format.
- Defined behaviour on stack exhaustion, or an explicit statement that it
  stays out of scope for 0.1.0.
- Measured cost of checked arithmetic (research question 4).

## Later

Structs, slices or references (with a new memory-model record), strings,
modules, a foreign-function interface, comment-preserving formatting,
stable node ids and structural patches, an LLVM backend as a second
consumer of the IR.
