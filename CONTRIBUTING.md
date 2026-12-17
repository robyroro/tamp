# Contributing

Tamp is at an early stage and the language may change in any way before
0.1.0. Issues that report bugs, unclear specification text or measurement
problems are the most useful contributions right now.

## Building and testing

Requirements: Rust 1.97 or later; on Windows, the Visual Studio Build Tools
with the C++ workload; elsewhere, a C compiler driver as `cc` (used only to
link).

```
cargo build
cargo test
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

`TAMP_DIFF_CASES=<n>` and `TAMP_DIFF_SEED=<n>` make the differential tests
(integer and float programs) run more or different random programs.

`cargo test --release -p tamp-codegen -- --ignored` checks the float
printer's digit algorithm against Rust's formatter on every positive finite
`f32` (about two minutes on a 6-core machine).

[fuzz/README.md](fuzz/README.md) describes the coverage-guided fuzz
targets for the front end and IR passes, which need a nightly compiler
and cargo-fuzz.

## Changes

- Language changes start with the specification: update SPECIFICATION.md in
  the same change as the implementation, and add a decision record in
  docs/decisions for anything with alternatives worth recording.
- Every new diagnostic gets a code in `tamp-diagnostics/src/codes.rs` and a
  row in docs/specification/diagnostics.md (a test enforces this), and a
  program in tests/programs/reject.
- Every new runtime behaviour gets a program in tests/programs/run with its
  expected output, so it is checked in both engines.
- Measurements in research/ must be reproducible from the scripts there.
  Do not add numbers that a script did not produce.
- Keep commits focused, with messages that explain why.

## License

Tamp is licensed under MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE).
Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
