# 0007: Memory model v0: scalars and value arrays only

Status: accepted

## Decision

Version 0 has scalars and fixed-size arrays of scalars with value semantics,
stored in locals. There are no references, pointers, heap allocation or
aliasing. Parameters are immutable, so arrays are passed by pointer without
an observable copy. Arrays are at most 64 KiB and cannot be returned.

## What this gives

Within the generated code, every memory access is to a local scalar or an
in-bounds element of a live local array: indexing is bounds-checked, there
are no pointers to escape a frame, and array slots are zeroed on entry. This
is a property of the code generator's design and is exercised by tests; it
is **not** a formal proof, and it does not cover the Cranelift backend
itself, the linker or the C runtime the program is linked against.

Stack exhaustion is a trap: each call checks the callee's estimated frame
against a 4 MiB budget recorded at entry (SPECIFICATION.md §6.7). Stack
probes prevent a frame from skipping the guard page.

## Consequences

The language cannot yet express data structures larger than a local array.
Adding references or heap memory needs a new decision record covering
aliasing, lifetimes and how safety is argued.
