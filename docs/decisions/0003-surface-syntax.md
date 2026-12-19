# 0003: Compact keyword-and-infix surface syntax

Status: accepted (provisional; to be revisited when more tokenizers are measured). The arithmetic part of the grouping rule is superseded by [0016](0016-multiplicative-precedence.md).

## Context

The language is meant to be written and read mostly by language models, so
token cost matters, but so does familiarity: a syntax a model has never seen
costs repair cycles that a token count does not show.

## Evidence

[research/tokenization](../../research/tokenization/README.md) measured ten
small programs in five candidate syntaxes and three baselines with two
tokenizer families (Qwen3 and Gemma 4, reconstructed from local model
files). The compact keyword-and-infix candidate used 342 / 409 tokens
(qwen3 / gemma4) against 522 / 599 for Rust, the lowest of the full
candidates on both. Prefix-call, positional and S-expression forms cost more
tokens despite, in the positional case, fewer characters. The same grammar
laid out over many lines cost about 1.5x the compact layout.

The evidence is limited: one small corpus, two tokenizer families, no
measurement of generation accuracy. See the study's threats to validity.

## Decision

- Familiar keyword-and-infix syntax (`fn`, `let`, `var`, `if`, `while`,
  `for`, `->`, C-family operators).
- A canonical **compact** layout (no optional whitespace, one function per
  line) printed by `tamp fmt`; a pretty layout exists for people.
- No implicit precedence between operator groups, no chained comparisons,
  no mixing of `&&` and `||`: a reader, human or model, never has to recall
  a precedence table, and the compiler offers the groupings as
  alternatives instead of guessing.
- ASCII only outside comments; no literal suffixes; one spelling per token.

Word-spelled types (`int` instead of `i64`) measured 10-12% cheaper because
both tokenizers split digits, but that is a tokenizer property that other
families may not share, so it was not adopted yet.

## Consequences

- Programs need more parentheses than in C or Rust. This costs tokens, which
  the study's corpus under-represents.
- The syntax decision is reopened if measurements on other tokenizer
  families (cl100k, o200k, Llama 3, Mistral) or of generation accuracy
  contradict it.
