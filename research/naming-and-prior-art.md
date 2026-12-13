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
search results, and possibly with trademarks. AXON was therefore used only
as a working name. The language was renamed **Tamp**; the search for a
replacement is recorded below and the decision in
docs/decisions/0010-name.md.

## Related projects (AI-oriented languages)

Found in the same searches; the descriptions are the projects' own, and
none of their claims (including token-efficiency figures) were checked:

- **ilo**: prefix notation, aimed at AI agents.
- **NURL**: a prefix-notation systems language with an LLVM backend.
- **NXL**, **ll-lang**, **KARN**, **AILang**: other languages that
  describe themselves as designed for models.

What this project does differently is an open question rather than a claim: the
distinguishing choices so far are measured syntax decisions (study 0),
checked semantics with no undefined behaviour, a reference interpreter used
as a differential oracle, and versioned machine-readable diagnostics.

## Choosing a replacement (2026-12-13)

Criteria, in order: no existing programming language of that name; no
widely used command-line tool of that name; short, pronounceable ASCII;
cheap to tokenize in prose (measured with the two local tokenizers of
study 0, as bare word, after a space, and capitalized after a space).

Every short English word checked was already registered as a package name on
crates.io, PyPI and npm, so registry availability of the bare word was not
used as a criterion; the crates are named `tamp-*` and are not published.

| candidate | tokens qwen3 (bare / " x" / " X") | gemma4 | finding |
|---|---|---|---|
| spar | 1 / 1 / 1 | 1 / 1 / 1 | crates.io `spar`: a statically typed scripting language (2026). Rejected. |
| crest | | | GitHub `xoaop/crest`: a compiled systems language. Rejected. |
| ridge | | | GitHub `ridge-lang/ridge`: an active language with releases and an LSP. Rejected. |
| brace | 1 / 1 / 1 | 1 / 1 / 1 | several small languages named Brace, including a C dialect on Rosetta Code. Rejected. |
| pith | 2 / 2 / 2 | 2 / 1 / 2 | GitHub `kacy/pith`: a language for coding agents with a Cranelift backend, the same niche. Rejected. |
| nib | 2 / 1 / 2 | 1 / 1 / 1 | an esoteric language and an array language of that name. Weak. |
| tarn | 2 / 1 / 2 | 2 / 1 / 1 | crates.io `tarn`: a recent CLI tool, so the command name would collide. Rejected. |
| tern | | | Tern, a well-known JavaScript code-analysis engine; crates.io `tern`, a popular migration tool. Rejected. |
| ember, glyph, forge, beam, alloy, … | 1 token | 1 token | all prominent existing software names (Alloy and BEAM in the language space). Rejected. |
| kerf, adze, tenon, quoin, … | mostly 2 | mostly 2 | 11-14 tokens over the six forms, against 9 for tamp; still registered names. Not preferred. |
| **tamp** | 2 / 1 / 2 | 2 / 1 / 1 | no programming language found. Existing uses: a compression library (brianpugh/tamp, with a Python CLI), a .NET build tool (tamp-build/tamp), an Ada microkernel project. **Chosen.** |

Empty token cells were not measured because the candidate was rejected
first. The searches cannot prove the absence of an unpublished or obscure
language, and are not a trademark search.
