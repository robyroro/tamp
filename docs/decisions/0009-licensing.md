# 0009: License: MIT OR Apache-2.0

Status: **proposed, pending the maintainer's decision.** No license has been
applied: the repository has no LICENSE files and the manifests declare no
license.

## Recommendation

Dual license under MIT OR Apache-2.0, the convention of the Rust ecosystem.

## Implications

- **Permissive.** Anyone may use, modify and redistribute the compiler,
  including in closed-source products, with attribution.
- **MIT** is short and widely compatible, including with GPLv2 projects.
- **Apache-2.0** adds an express patent license from contributors and a
  patent-retaliation clause, and requires stating significant changes. It
  is not compatible with GPLv2-only code.
- **Dual licensing** lets each user choose; contributions are accepted under
  both (the usual "inbound = outbound" rule, stated in CONTRIBUTING.md once
  adopted).
- Programs compiled by AXON are not affected by the compiler's license in
  either case: the generated runtime is emitted code, not copied library
  source. This should be stated explicitly in the README once a license is
  chosen.
- Alternatives: MIT alone (simplest, no patent grant); Apache-2.0 alone
  (patent grant, not GPLv2-compatible); a copyleft license such as
  MPL-2.0 or GPL-3.0 (requires sharing modifications; less common for
  compilers in this ecosystem).

## To apply

Add `LICENSE-MIT` and `LICENSE-APACHE` naming the copyright holder, set
`license = "MIT OR Apache-2.0"` in the workspace manifest, and update the
README.
