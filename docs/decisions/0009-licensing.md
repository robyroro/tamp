# 0009: License: MIT OR Apache-2.0

Status: accepted (2026-12-13, by the maintainer).

## Decision

Dual license under MIT OR Apache-2.0, the convention of the Rust ecosystem.

## Implications

- **Permissive.** Anyone may use, modify and redistribute the compiler,
  including in closed-source products, with attribution.
- **MIT** is short and widely compatible, including with GPLv2 projects.
- **Apache-2.0** adds an express patent license from contributors and a
  patent-retaliation clause, and requires stating significant changes. It
  is not compatible with GPLv2-only code.
- **Dual licensing** lets each user choose; contributions are accepted under
  both (the usual "inbound = outbound" rule, stated in CONTRIBUTING.md).
- Programs compiled by Tamp are not affected by the compiler's license in
  either case: the generated runtime is emitted code, not copied library
  source. The README states this.
- Alternatives: MIT alone (simplest, no patent grant); Apache-2.0 alone
  (patent grant, not GPLv2-compatible); a copyleft license such as
  MPL-2.0 or GPL-3.0 (requires sharing modifications; less common for
  compilers in this ecosystem).

## Applied as

- `LICENSE-MIT`, with the copyright line `Copyright (c) 2026 Robert
  Vind-Gardoș`, and `LICENSE-APACHE`, the license terms without the
  optional "how to apply" appendix.
- `license = "MIT OR Apache-2.0"` in the workspace manifest, inherited by
  every crate.
- Third-party material is not relicensed: the tokenizer vocabularies used by
  the research scripts are reconstructed from model files under their own
  licenses and are not committed (`.gitignore`).
