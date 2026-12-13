# 0004: Checked integer arithmetic; traps end the program

Status: accepted

## Context

Integer overflow, division by zero, out-of-range shifts and conversions,
and out-of-bounds indexing need defined behaviour. Common choices: undefined
(C), wrap (Java), checked in debug and wrapping in release (Rust), checked
always (Swift, Zig's safe modes).

## Decision

All of them are **checked in every build mode** and end the program with a
trap: message `tamp: trap: <kind>` on stderr, exit status 101. Wrapping is
available explicitly with `+% -% *%`. There is no undefined behaviour and no
build-mode-dependent behaviour.

Traps are not recoverable in this version: there is no exception or result
mechanism yet.

## Consequences

- A program means the same thing at `-O0` and with optimizations; the
  golden tests run both.
- Every checked operation costs a compare and branch. The cost has not been
  measured.
- Model-written code that overflows fails loudly instead of producing a
  plausible wrong answer.
