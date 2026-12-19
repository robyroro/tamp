# Roadmap

Milestones are ordered; each ends with its tests passing in CI.

| milestone | content | status |
|---|---|---|
| 0. Research | prior art, naming search, tokenization studies 0 and 1 | done |
| 1. Front end | lexer, parser, canonical printer, diagnostics | done |
| 2. Semantics | name resolution, type checking, typed HIR | done |
| 3. IR | lowering, verifier, reference interpreter | done |
| 4. Native code | Cranelift backend, generated runtime, linking | done; tested in CI on Linux (x86-64), macOS (arm64) and Windows (x86-64) |
| 5. Testing | golden programs, reject corpus, differential testing, determinism, coverage-guided fuzzing | done |
| 6. Tooling | `tamp` CLI, JSON diagnostics | done; structural representation (ADR 0008) pending |
| 7. Publication | name, license, public repository, CI running | done: Tamp, MIT OR Apache-2.0, github.com/robyroro/tamp, CI green |
| 8. 0.1.0 | criteria below | not started |

## Before 0.1.0

- Tokenization study repeated with at least two more tokenizer families:
  done (study 1: OpenAI, DeepSeek and Mistral tokenizers, and the Qwen3
  reconstruction checked against its upstream tokenizer).
- A first generation-accuracy experiment (research question 2): pilot
  done on three local models. Tamp is correct 32%, 58% and 85% of the
  time, Rust 63%, 65% and 85%: the gap closes as the model gets
  stronger. The grouping rule is the most common Tamp error; the
  compiler's own suggestions repair it. First repair run (research
  question 3), on qwen2.5:7b: with up to three rounds of diagnostics
  Tamp rises from 32% to 62%, Rust from 63% to 78%. The JSON
  diagnostics repair fewer programs than the readable ones (55%
  against 62%) at twice the length. Next: finish the repair run on
  Gemma, run it on qwen3:4b, a shorter JSON report, more samples,
  hosted models.
- Code generation, guided by benchmark 1 (run 2: Tamp 0.98-1.75 times
  rustc without checks on eight loop programs): loop rotation brought
  `matmul` from 1.75 to 1.23 (run 3, decision 0014); self tail calls as
  loops and grouped stack checks made `tak` 20% faster (run 4, decision
  0015), where Tamp is 1.39 times rustc once the Rust version is
  measured correctly. Next: `heapsort` (1.33) and `matmul` (1.19).
  Overflow checks themselves are within 4% of wrapping arithmetic on
  benchmark 0.

## Later

Structs, slices or references (with a new memory-model record), strings,
modules, a foreign-function interface, comment-preserving formatting,
stable node ids and structural patches, an LLVM backend as a second
consumer of the IR.
