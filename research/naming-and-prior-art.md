# Naming and prior art (searched 2026-12-13)

These are notes from web searches made before choosing a public name. They
record what was found, not a legal opinion. Re-check them before
publishing.

## "AXON": existing uses found

| where | what |
|---|---|
| PyPI, package `axon-lang` | a domain-specific language for AI agents |
| crates.io, crate `axon-lang` | a crate described as a "formal cognitive language" (version 2.11.0 at the time) |
| PyPI, `axon-dsl` | another DSL using the name |
| GitHub, `colwill/axon` | "AI eXchange Optimised Notation" |
| SkySpark (SkyFoundry) | "Axon", an established scripting and query language used with Project Haystack |
| AxonIQ / Axon Framework; Axon Enterprise | companies and products using the name in software |

The GitHub repository `robyroro/axon` did not exist at the time of the
search.

## Assessment

The name is heavily used, including by **two other programming languages**
(SkySpark Axon, and the `axon-lang` packages, which also target AI use) and
by software companies. Publishing a language called AXON would collide in
package registries (`axon-lang` is taken on both PyPI and crates.io), in
search results, and possibly with trademarks. **AXON is a working name
only**; a public name should be chosen by the maintainer before
publication.

## Related projects (AI-oriented languages)

Found in the same searches; the descriptions are the projects' own, and
none of their claims (including token-efficiency figures) were checked:

- **ilo**: prefix notation, aimed at AI agents.
- **NURL**: a prefix-notation systems language with an LLVM backend.
- **NXL**, **ll-lang**, **KARN**, **AILang**: other languages that
  describe themselves as designed for models.

What AXON does differently is an open question rather than a claim: the
distinguishing choices so far are measured syntax decisions (study 0),
checked semantics with no undefined behaviour, a reference interpreter used
as a differential oracle, and versioned machine-readable diagnostics.
