# 0001: Implement the compiler in Rust as a Cargo workspace

Status: accepted

## Context

The project brief requires a Rust implementation. The question is how to
structure it.

## Decision

One Cargo workspace with one crate per phase (`tamp-diagnostics`,
`tamp-syntax`, `tamp-sema`, `tamp-ir`, `tamp-codegen`, `tamp-cli`). A crate is
added only when it has code. All crates forbid `unsafe` code. The minimum
Rust version is 1.97, required by Cranelift 0.138.

## Consequences

- Phase boundaries are enforced by the crate graph: the front end cannot
  depend on the backend.
- The front end and interpreter build without Cranelift, which keeps them
  usable as a library (for example, a checker embedded in another tool).
- A recent toolchain is required; this is acceptable before 0.1.0.
