# AXON

AXON is an experimental systems programming language designed to be written
and read mainly by language models, and compiled to native code. Its
priorities: low token cost, a grammar with no hidden precedence, no undefined
behaviour, machine-readable diagnostics, and a deterministic compiler.

> **Status: pre-release, version 0.0.0.** The language is a small core
> (integers, floats, booleans, fixed-size arrays, functions, loops) and
> changes without notice. "AXON" is a working name: the name is already used
> by other languages and products (see
> [research/naming-and-prior-art.md](research/naming-and-prior-art.md)).
> No license has been chosen yet.

```
fn gcd(a:u64,b:u64)->u64{var x=a;var y=b;while y!=0{let t=x%y;x=y;y=t;}x}
fn main(){print(gcd(1071,462));}
```

```
$ axon run gcd.ax
21
```

That is the canonical layout `axon fmt` produces: one function per line, no
optional whitespace. `axon fmt --pretty` prints an indented form.

## What is different

- **No precedence table to remember.** `a+b*c` is an error. The diagnostic
  offers `(a+b)*c` and `a+(b*c)` as alternative fixes, and the compiler
  never guesses. Comparisons do not chain, and `&&` does not mix with `||`.
- **Checked by default, in every build.** Integer overflow, division by zero,
  bad shifts, lossy conversions and out-of-bounds indexes trap with a named
  error and exit status 101. `+% -% *%` wrap explicitly. Nothing is
  undefined.
- **No implicit conversions.** `i32` to `i64` is written `i64(x)`. Literals
  take their type from context.
- **Diagnostics for tools.** `--diagnostics=json` emits versioned JSON Lines
  with stable codes, byte spans, expected and actual types, and
  machine-applicable edits ([format](docs/specification/diagnostics.md)).
- **Two engines, one meaning.** A reference interpreter defines behaviour.
  Native code from the Cranelift backend is tested against it, byte for
  byte, on golden programs and on randomly generated ones.
- **Syntax chosen by measurement.** Candidate syntaxes were compared with
  real tokenizers before committing to one
  ([study](research/tokenization/README.md)). On that small corpus the chosen
  syntax used about two thirds of Rust's tokens on two tokenizer families;
  other families have not been measured yet.

## Building

Requirements: Rust 1.97+; on Windows, the Visual Studio Build Tools (C++
workload) for `link.exe`; on Linux or macOS, a C compiler driver as `cc`
(used only to link).

```
cargo build --release
./target/release/axon --version
```

Native code generation has been run on Windows x86-64 only so far. The
Linux and macOS paths are implemented but have not been run.

## Using

```
axon check   file.ax          # parse and type-check
axon fmt     file.ax          # canonical form
axon emit-ir file.ax          # verified IR
axon build   file.ax -o out   # native executable
axon run     file.ax          # build and run (not sandboxed)
axon interp  file.ax          # reference interpreter, with limits
```

Add `--diagnostics=json` to any command for machine-readable output. See
[docs/cli.md](docs/cli.md). `axon run` executes the program as an ordinary
process; use `axon interp` for programs you do not trust
([SECURITY.md](SECURITY.md)).

## Documentation

- [SPECIFICATION.md](SPECIFICATION.md): the language, draft 0
- [docs/architecture](docs/architecture/overview.md): compiler structure and
  [IR](docs/architecture/ir.md)
- [docs/decisions](docs/decisions/README.md): design decisions and their
  alternatives
- [research](research/README.md): questions, hypotheses and measurements
- [ROADMAP.md](ROADMAP.md), [CONTRIBUTING.md](CONTRIBUTING.md),
  [CHANGELOG.md](CHANGELOG.md)

## Limitations

Not in this version: strings, structs, references, heap memory, modules,
printing floats, a foreign-function interface. Native programs do not handle
stack exhaustion gracefully. Performance has not been measured, and no
performance claims are made.

## License

Not yet chosen. The proposal (MIT OR Apache-2.0) and its implications are in
[docs/decisions/0009-licensing.md](docs/decisions/0009-licensing.md).
