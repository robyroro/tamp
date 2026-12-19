# Research

This directory holds the questions the project is trying to answer, how they
are measured, and the data. It is not a paper: results here are working
notes with their limitations stated, and nothing is claimed beyond what the
data shows.

## Questions

1. **Token cost.** Does a syntax designed for compactness reduce the tokens a
   model must read and write for the same program, across tokenizer
   families? (Studies 0 and 1: [tokenization](tokenization/README.md).)
2. **Generation accuracy.** Do models write correct Tamp more or less often
   than equivalent Rust, C or Python, given the same instructions? Do the
   grouping rules (no implicit precedence) reduce or increase errors?
   (Pilot on three local models: [generation](generation/README.md).)
3. **Repair loops.** Do machine-readable diagnostics with alternative
   suggestions reduce the number of compile-fix iterations a model needs?
   (First repair run, on one local model: [generation](generation/README.md#repair-research-question-3-2026-12-18).)
4. **Cost of checking.** What do always-on overflow and bounds checks cost
   in native code, measured against the same programs compiled with
   wrapping arithmetic?

## Hypotheses (not yet tested unless marked)

- H1: Compact keyword-and-infix syntax costs fewer tokens than Rust for the
  same programs. *Supported on one corpus with six tokenizers from five
  families (studies 0 and 1): 0.64-0.68 of Rust's tokens on every one.
  Not yet tested on other corpora.*
- H2: Layout (whitespace) is a larger share of token cost than keyword
  choice. *Supported in studies 0 and 1: the multi-line layout costs
  1.45-1.53 times the compact one on all six tokenizers.*
- H3: Requiring explicit grouping does not reduce first-attempt correctness
  of model-written code. *Not supported in the pilot (three local models,
  26 tasks): grouping errors were the most common Tamp error for two of
  the three models and cost every model correct programs; adding the
  parentheses the compiler suggests would have raised Tamp from 32% to
  45% (`qwen2.5:7b`), 58% to 81% (`qwen3:4b`) and 85% to 88% (Gemma 4
  26B), against 63%, 65% and 85% for Rust. Not yet tested on hosted
  models.*
- H4: JSON diagnostics with edit suggestions reduce repair iterations
  compared with human-format diagnostics. *Not supported in the first
  repair run (`qwen2.5:7b`, 49 failed Tamp programs, up to three
  rounds): JSON diagnostics repaired 18, readable ones 24, at every
  round fewer with JSON, and the JSON report is about twice as long.
  Not yet tested on stronger or hosted models.*
- H5: Always-on overflow checks cost little in typical code. *Mixed
  (benchmark 0): no measurable cost in three of five kernels, 39% and 109%
  in the two most arithmetic-dense ones. Checking narrow types at their own
  width brought the second from 109% to 24%, and range analysis brought
  all five to within 4% of wrapping arithmetic. Benchmark 1 (nine
  programs) did not measure Tamp without checks; there, the gap to rustc
  (1.00-1.94 times on loop programs) comes mostly from code generation
  and calls.*

## Method requirements

- Real tokenizers, run locally, with the reconstruction method and its
  validation status recorded. No estimates from character counts.
- Corpora checked in, with how they were produced.
- Every number in a results file is produced by a script in this directory.
  No hand-entered or estimated results.
- Threats to validity written next to results.
- Benchmarks of generated code are run only with a stated machine, compiler
  version and command line, and reported with variance; there are none yet.

## Other notes

- [benchmarks](benchmarks/README.md): benchmark 0, cost of checked
  arithmetic (research question 4).
- [benchmarks/b1](benchmarks/b1/README.md): benchmark 1, nine programs
  in Tamp and Rust.
- [naming-and-prior-art.md](naming-and-prior-art.md): name conflicts and
  related projects found before choosing a public name.
