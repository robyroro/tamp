# Fuzzing

Coverage-guided fuzz targets for [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz)
(libFuzzer). This crate is not part of the main workspace, because it needs
a nightly compiler.

| target | input | checks |
|---|---|---|
| `parse` | any UTF-8 text | lexing and parsing do not panic; every diagnostic span and suggestion edit lies inside the source, on character boundaries; human and JSON rendering do not panic. If the text parses: both printed styles parse again, compact printing is a fixpoint, pretty printing is a fixpoint and prints back to the same compact text |
| `pipeline` | any UTF-8 text that parses | type checking does not panic and its diagnostics are well formed. If the program checks: the IR verifies after lowering and after each optimizing pass (inlining, tail calls, loop rotation, range analysis), and the interpreter gives the same output and outcome on the lowered IR and on the optimized IR. A range proof that fails at run time is a failure. Runs that stop at an interpreter limit are not compared, because the passes change how much fuel, call depth and memory a program uses |

Native code is not fuzzed here; the differential tests
(`crates/tamp-cli/tests/differential.rs`) compare it with the interpreter
on generated programs.

## Running

```
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked
mkdir -p fuzz/corpus/parse fuzz/corpus/pipeline
cargo +nightly fuzz run parse fuzz/corpus/parse tests/programs examples -- -dict=fuzz/tamp.dict -max_len=4096 -max_total_time=600
cargo +nightly fuzz run pipeline fuzz/corpus/pipeline tests/programs examples -- -dict=fuzz/tamp.dict -max_len=4096 -max_total_time=600
```

The first directory is the working corpus, which libFuzzer fills with
inputs that reach new code (it is not checked in, and must exist before the
first run). `tests/programs` and
`examples` are seeds, read but not written. `tamp.dict` lists the language's
keywords, type names and multi-character operators. An input that fails is
written to `fuzz/artifacts/<target>/`; `cargo +nightly fuzz run <target>
<file>` replays it.

On Windows (MSVC), the targets are built with AddressSanitizer and need its
runtime DLL on `PATH`, from the Visual Studio Build Tools, for example:

```
$env:PATH = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\<version>\bin\Hostx64\x64;" + $env:PATH
```

Without a sanitizer (`-s none`) the targets do not link with MSVC.

CI runs each target for one minute on Linux on every push and pull
request, and keeps the failing inputs as a build artifact.

## Results

First runs (2026-12-17, Windows, AMD Ryzen 5 3600, AddressSanitizer),
each continuing from the previous run's corpus. Coverage is libFuzzer's
count of instrumented code points reached, at the end of the last run;
the corpus is that run's.

| target | runs | inputs run | coverage | corpus | failures |
|---|---|---|---|---|---|
| `parse` | 2 min, then 15 min | 46,249 + 297,708 | 2,121 | 1,055 inputs, 305 KB | none |
| `pipeline` | 3 min, then 15 min | 179,747 + 556,383 | 7,172 | 1,768 inputs, 631 KB | none |

No failures in about 35 minutes is evidence of robustness on inputs near
the seed programs, not proof of it: the targets mostly mutate those
programs, and `pipeline` only reaches type checking for inputs that parse.
