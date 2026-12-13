# Security

## Supported versions

None yet. Tamp is pre-release (0.0.0); fixes go to `main`.

## Reporting a vulnerability

Please report security issues privately to the maintainer through GitHub's
private vulnerability reporting on the repository, once it is published,
rather than in a public issue.

## Trust model

| component | trusts its input? | notes |
|---|---|---|
| `tamp check`, `fmt`, `emit-ir` | no | Input is size-limited (8 MiB, 1M tokens, nesting 128). The compiler is written in safe Rust (`unsafe_code = "forbid"` in every crate). A crash or hang on any input is a bug. |
| `tamp interp` | no | Runs in-process with an instruction budget, a call-depth limit and a memory budget for frames (512 MiB by default), with an explicit frame stack, and performs no I/O except writing the program's output to stdout. |
| `tamp build` | no | Compiles and then runs the platform linker (`link.exe` or `cc`/`$TAMP_CC`) with fixed arguments. |
| `tamp run` | **yes** | Executes the compiled program as a normal child process with your privileges. **It is not sandboxed.** Tamp v0 programs can only write to stdout/stderr and exit, but no operating-system mechanism enforces that. Do not use `tamp run` on programs you do not trust; use `tamp interp`. |

## What the generated code guarantees

See docs/decisions/0007-memory-model-v0.md. In short: all array accesses are
bounds-checked, there are no pointers, and integer errors trap. This is a
design property backed by tests (golden programs and differential testing
against the interpreter), not a formal proof, and it does not extend to
Cranelift, the linker or the C runtime. Running out of the 4 MiB stack
budget is a `stack_overflow` trap, provided the operating system gives the
process its usual 8 MiB main-thread stack (SPECIFICATION.md §6.7).

## Dependencies

Runtime dependencies of the compiler are the Cranelift crates, `target-lexicon`
and `cc` (used only to locate `link.exe` on Windows). `Cargo.lock` is
committed and CI builds with `--locked`.
