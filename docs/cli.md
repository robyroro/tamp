# The `tamp` command

```
tamp <command> [options] <file.tamp>
tamp --version
```

| command | does |
|---|---|
| `check` | parse and type-check; `main` is not required |
| `fmt` | print the canonical form to stdout (`--pretty` for the indented layout) |
| `emit-ir` | print the verified IR |
| `build` | compile to a native executable: `-o <path>`, default next to the input |
| `run` | build into a temporary directory, run, delete |
| `interp` | run in the reference interpreter: `--fuel <n>` (default 10^10 instructions), `--max-call-depth <n>` (default 100,000), `--max-memory <bytes>` for all active frames (default 512 MiB) |

| option | |
|---|---|
| `--diagnostics=human` | readable diagnostics on stderr (default) |
| `--diagnostics=json` | JSON Lines on stderr, see [specification/diagnostics.md](specification/diagnostics.md) |
| `-O0` | disable inlining, self tail calls as loops, loop rotation and Cranelift optimizations (`build`, `run`; also `emit-ir` and `interp`, which then show and run the IR without them) |
| `--drop-comments` | let `fmt` format a file that has comments, dropping them |

## Exit codes

| code | meaning |
|---|---|
| 0 | success |
| 1 | the program has errors |
| 2 | invalid usage, or the input cannot be read |
| 3 | toolchain failure: no linker, link error, cannot write output; or the native program was killed by a signal (Unix) |
| 4 | `interp` stopped at its instruction, call-depth or memory limit |

For `run` and `interp`, a program that compiles exits with **its own**
status (low 8 bits), so these codes overlap with program statuses. When the
distinction matters, use `--diagnostics=json`: the final `tamp.summary`
line reports whether compilation succeeded. A trap exits with 101.

## `run` is not a sandbox

`tamp run` executes the compiled program as an ordinary child process with
the user's privileges. Tamp programs in this version can only write to
stdout and stderr and exit, because the language has no other I/O, but the
executable is not isolated by any operating-system mechanism. Do not run
untrusted programs this way; use `tamp interp`, which executes in-process
with limits and performs no I/O except writing to stdout.

## Toolchain requirements

- **Windows (x86-64, aarch64):** the Visual Studio Build Tools with the C++
  workload, for `link.exe` and the static C runtime. It is located through
  the Visual Studio installation; it need not be on `PATH`.
- **Linux and macOS:** a C compiler driver as `cc` (or `$TAMP_CC`), used
  only to link.
