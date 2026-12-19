# Compiler architecture

```
source ──lex──▶ tokens ──parse──▶ AST ──check──▶ typed HIR ──lower──▶ IR
    ──inline, loop tail calls, rotate loops (not at -O0)──▶ IR ──ranges──▶ IR ──verify──▶ IR
                               │
             ┌─────────────────┴─────────────────┐
             ▼                                   ▼
    reference interpreter                 Cranelift backend
    (tamp interp)                         ──▶ object ──link──▶ executable
```

| crate | responsibility |
|---|---|
| `tamp-diagnostics` | spans, the diagnostic type, the code registry, human and JSON renderers |
| `tamp-syntax` | lexer, recursive-descent parser, AST, canonical printer |
| `tamp-sema` | name resolution, type checking, typed HIR |
| `tamp-ir` | IR, lowering from HIR, inlining, self tail calls, loop rotation, range analysis, verifier, text printer, reference interpreter |
| `tamp-codegen` | IR to Cranelift, generated runtime, platform linker invocation |
| `tamp-cli` | the `tamp` binary |

Dependencies point one way, down this table; only `tamp-cli` depends on
`tamp-codegen`.

## Principles

- **Determinism.** Every phase is a pure function of its input. Output order
  never depends on hash-map iteration; maps used for lookup are never
  iterated to produce output.
- **Errors are data.** Every phase reports through `Diagnostic` values with
  stable codes. The parser stops at the first error in a function and
  resumes at the next top-level `fn`; the checker reports all errors it can
  find without cascading from `Error` types.
- **One semantics, two engines.** The interpreter defines observable
  behaviour (stdout, exit status, trap kind). The backend must match it, and
  the differential tests check that it does.
- **Bounded work.** Input size, token count and nesting depth are limited;
  the parser and interpreter do not recurse on unbounded input (the
  interpreter keeps an explicit frame stack).
- **No unsafe code.** Every crate sets `unsafe_code = "forbid"`.

## Phases

**Lexer.** A hand-written scanner over bytes. It rejects non-ASCII outside
comments, so identifiers, keywords and operators have exactly one spelling.

**Parser.** Recursive descent with one token of lookahead. Grouping rules
(two arithmetic levels, no implicit precedence between any other
operator groups, non-associative comparisons) are enforced in the grammar, and their diagnostics carry
alternative parenthesizations as suggestions. `NodeId`s are assigned in
parse order and are not stable across edits.

**Checker.** Collects signatures first, so functions may be used before
their definition, then checks bodies with bidirectional typing for literals
(SPECIFICATION.md §5.1). It produces a HIR in which every expression has a
type, locals are numbered per function, and names are resolved.

**Lowering.** Translates HIR to the IR in one pass, left to right.
Short-circuit operators become branches. Array-valued expressions are first
evaluated into fresh locals. Unreachable blocks are removed.

**Range analysis.** Marks checked `+ - *` that cannot overflow, array
accesses that cannot be out of bounds and conversions that cannot fail as
proven, so the backend can omit their checks
([decision 0012](../decisions/0012-range-analysis.md)).

**Verifier.** Checks the IR invariants in [ir.md](ir.md). It runs on every
compilation; a failure is reported as `TAMP-E9901` (internal compiler error).

**Interpreter.** Executes IR with exact `i128` arithmetic for range checks,
an instruction budget, a call-depth limit and a memory budget.

**Backend.** Each IR function becomes a Cranelift function with `Local`
linkage. Locals become Cranelift `Variable`s (scalars) or stack slots
(arrays); Cranelift builds SSA. Every check is an explicit branch to a cold
block that calls the runtime's trap stub for that kind. The runtime is
written in Cranelift IR in the same object: integer, boolean and float
printing, a write-all loop, trap stubs, and the C `main` symbol. Float
printing computes the shortest digits with Ryu over 128-bit tables that the
compiler builds and stores in the object
(docs/decisions/0011-float-output-format.md); the float printer and its
tables are emitted only if the program prints a float. The object imports
`write` (`_write` on Windows), `exit`, `memcpy`, `memset` and, on Windows,
`_setmode`, and is linked against the platform C runtime.

Before every call the caller compares the stack pointer with a limit that C
`main` records at entry (4 MiB below its own stack pointer) plus a
conservative estimate of the callee's frame, and traps with
`stack_overflow` if the frame would not fit. This is the one trap the
interpreter never raises; it has its own limits instead.

## Why an interpreter as oracle

The interpreter is small and written for clarity, not speed. It is the
executable form of the dynamic semantics: when the spec is unclear, the
interpreter's behaviour is the current answer, and the differential tests
turn every disagreement with native code into a test failure.
