# 0002: Use Cranelift, not LLVM, for native code

Status: accepted

## Options

| | Cranelift | LLVM (via `inkwell` or `llvm-sys`) |
|---|---|---|
| build dependency | pure Rust crates from crates.io | a matching LLVM installation (C++), version-locked bindings |
| code quality | good, fewer optimizations | best available |
| compile speed | fast | slower, especially optimized |
| targets | x86-64, aarch64, s390x, riscv64 | nearly all |
| determinism | deterministic output (tested here) | deterministic with care |
| safety of the Rust API | safe API | bindings require `unsafe` |

## Decision

Cranelift. For a project whose first goals are a correct, reproducible,
easy-to-build compiler, the build simplicity, safe API and compile speed
outweigh peak code quality. Every crate here can keep `unsafe_code =
"forbid"`; LLVM bindings would require exceptions.

The IR is ours, not Cranelift's, so an LLVM backend can be added later as a
second consumer of the same verified IR, checked by the same differential
tests.

## Consequences

- Generated code is slower than LLVM's on compute-heavy code. Benchmark 0
  (research/benchmarks) measured Tamp without overflow checks at 1.2-2.6x
  the run time of rustc `-O3` on five small kernels, which mixes backend
  and language differences.
- Linking needs the platform linker (`link.exe` or `cc`). Cranelift does not
  link.
