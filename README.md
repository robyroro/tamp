# Tamp

Tamp (to *tamp*: to pack down firmly) is an experimental systems programming
language designed to be written and read mainly by language models, and
compiled to native code. Its priorities: low token cost, a grammar with one
precedence rule, no undefined behaviour, machine-readable diagnostics, and
a deterministic compiler.

> **Status: pre-release, version 0.0.0.** The language is a small core
> (integers, floats, booleans, fixed-size arrays, functions, loops) and
> changes without notice. The project was developed under the working name
> AXON and renamed because that name is taken by other languages
> ([decision](docs/decisions/0010-name.md)).

```
fn gcd(a:u64,b:u64)->u64{var x=a;var y=b;while y!=0{let t=x%y;x=y;y=t;}x}
fn main(){print(gcd(1071,462));}
```

```
$ tamp run gcd.tamp
21
```

That is the canonical layout `tamp fmt` produces: one function per line, no
optional whitespace. `tamp fmt --pretty` prints an indented form.

## What is different

- **One precedence rule.** `*` binds tighter than `+`, as in school.
  Nothing else has precedence: `a&b+c` is an error, and the diagnostic
  offers `(a&b)+c` and `a&(b+c)` as alternative fixes; the compiler
  never guesses. Comparisons do not chain, and `&&` does not mix with
  `||`. The rule was relaxed from "no precedence at all" after a
  generation experiment ([decision 0016](docs/decisions/0016-multiplicative-precedence.md)).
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
./target/release/tamp --version
```

Native code generation has been run on Windows x86-64 only so far. The
Linux and macOS paths are implemented but have not been run.

## Using

```
tamp check   file.tamp          # parse and type-check
tamp fmt     file.tamp          # canonical form
tamp emit-ir file.tamp          # verified IR
tamp build   file.tamp -o out   # native executable
tamp run     file.tamp          # build and run (not sandboxed)
tamp interp  file.tamp          # reference interpreter, with limits
```

Add `--diagnostics=json` to any command for machine-readable output. See
[docs/cli.md](docs/cli.md). `tamp run` executes the program as an ordinary
process; use `tamp interp` for programs you do not trust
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
a foreign-function interface. Performance has been
measured on five small kernels
([benchmark 0](research/benchmarks/README.md)) and nine small programs
([benchmark 1](research/benchmarks/b1/README.md)) on one machine, so no
general performance claims are made.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

The license covers the compiler and this repository. It places no
conditions on programs you compile with Tamp: the runtime support in a
compiled executable is code the compiler generates, not a copy of library
source from this repository.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
