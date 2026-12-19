# Tokenization study 0: surface syntax candidates

Status: preliminary measurement, used as one input to ADR 0003. These numbers
are token counts for a small hand-written corpus. They say nothing about
whether a model writes correct programs in a given syntax; that question needs
generation experiments (see `research/README.md`).

[Study 1](#study-1-four-more-tokenizer-families-2026-12-18), at the end,
repeats the measurement with four more tokenizer families and validates
the `qwen3` reconstruction.

## Question

For the same set of small programs, how many tokens does each candidate Tamp
surface syntax use, compared with idiomatic Rust, C and Python, across
tokenizers from different model families?

## Corpus

`corpus/` holds ten programs (`add`, `max3`, `fib_rec`, `fib_iter`, `gcd`,
`sum_range`, `is_prime`, `collatz`, `array_sum`, `main_print`) written in each
representation:

| file | representation |
|---|---|
| `rust.txt` | Rust, rustfmt layout |
| `c.txt` | C99 with `<stdint.h>` types, clang-format-like layout |
| `python.txt` | Python 3 with type hints, black-like layout |
| `cand_a_compact.txt` | candidate A: keyword + infix syntax, no optional whitespace |
| `cand_a_block.txt` | candidate A, same grammar, Rust-like multi-line layout |
| `cand_s_expr.txt` | candidate S: S-expressions |
| `cand_prefix_call.txt` | candidate P: candidate A with every operator written as a call (`add(a,b)`) |
| `cand_positional.txt` | candidate D: one-letter keywords, unnamed positional locals (`$0`, `$1`) |
| `ablation_a_noarrow.txt` | candidate A without `->` before the return type (generated with sed) |
| `ablation_a_wordtypes.txt` | candidate A with `i64` spelled `int` (generated with sed) |

All versions of a program use the same algorithm. The baselines use the layout
their standard formatters produce, because that is what models usually emit.

## Tokenizers

Only tokenizers available offline on the development machine were used:

| label | source | family | vocab |
|---|---|---|---|
| `qwen3` | Qwen3 4B GGUF (Ollama blob `sha256:3e4cb141...`) | byte-level BPE, `qwen2` pre-tokenizer | 151,936 |
| `gemma4` | Gemma 4 26B A4B Q4_K_M GGUF (LM Studio, `sha256:84963bde...`) | SentencePiece-style BPE with byte fallback | 262,144 |

The Qwen2.5 3B GGUF tokenizer gives counts identical to `qwen3` on this corpus,
so it is not reported separately.

`tools/extract_gguf_tokenizer.py` rebuilds a Hugging Face `tokenizers`
tokenizer from the vocabulary and merges stored in the GGUF file. **The
reconstruction is checked only by round-trip decoding and has not yet been
compared token-for-token with the reference implementations** (llama.cpp, or
the upstream `tokenizer.json`).

Not measured, because no offline copy was available: OpenAI `cl100k_base` /
`o200k_base`, Llama 3, Mistral, DeepSeek, and Anthropic tokenizers. The
Anthropic tokenizer is only reachable through a hosted API. These gaps matter:
the two tokenizers above split digit runs into single digits, which is not true
of every family.

## Reproduce

```
pip install tokenizers gguf
python tools/extract_gguf_tokenizer.py <qwen3.gguf> .cache/qwen3.json
python tools/extract_gguf_tokenizer.py <gemma4.gguf> .cache/gemma4.json
python tools/measure.py .cache/qwen3.json .cache/gemma4.json
```

`.cache/` is git-ignored. Model-derived vocabularies are not redistributed.
Raw per-program counts are in `results/tokens.csv`, and the table below is
`results/summary.md`.

## Results (2026-12-13)

| representation | chars | qwen3 | gemma4 | qwen3 vs rust | gemma4 vs rust |
|---|---|---|---|---|---|
| ablation_a_wordtypes | 659 | 300 | 367 | 0.57 | 0.61 |
| ablation_a_noarrow | 641 | 335 | 408 | 0.64 | 0.68 |
| cand_a_compact | 659 | 342 | 409 | 0.66 | 0.68 |
| cand_prefix_call | 773 | 379 | 463 | 0.73 | 0.77 |
| cand_positional | 587 | 395 | 416 | 0.76 | 0.69 |
| python | 1153 | 416 | 461 | 0.80 | 0.77 |
| cand_s_expr | 889 | 433 | 445 | 0.83 | 0.74 |
| cand_a_block | 1255 | 513 | 591 | 0.98 | 0.99 |
| rust | 1298 | 522 | 599 | 1.00 | 1.00 |
| c | 1490 | 597 | 721 | 1.14 | 1.20 |

## Observations

1. **Layout costs more than grammar.** The same grammar in multi-line layout
   (`cand_a_block`) takes 1.45-1.50x the tokens of the compact layout. Most of
   the gap between candidate A and Rust comes from whitespace and newlines,
   not from keywords.
2. **Fewer characters is not fewer tokens.** The positional form has the fewest
   characters (587) but more tokens than candidate A on both tokenizers. `$`
   followed by a digit rarely merges, and single-letter keywords save nothing
   over `fn`, `let`, `while`, which are already single tokens.
3. **Prefix calls cost more than infix.** Writing `add(a,b)` instead of `a+b`
   adds about 3 tokens per operator.
4. **S-expressions are mid-range.** They are cheap on gemma4 relative to Rust,
   but costlier than candidate A on both tokenizers. The parentheses rarely
   merge with neighbouring tokens.
5. **Digits are split.** Both tokenizers encode `i64` as `i`, `6`, `4`.
   Spelling types as words would save 10-12% on this corpus. Because this
   depends on how a tokenizer handles digits, and the measured families are
   known to differ there, the result is recorded but not acted on until
   digit-grouping tokenizers have been measured.
6. Dropping `->` saves about 2%, which is within the variation expected from
   corpus choice.

## Threats to validity

- The corpus is tiny (10 programs, ~70 lines of Rust), written by the
  experimenter, and dominated by integer arithmetic and loops.
- Only two tokenizer families were measured, and both were reconstructed
  rather than run from the reference implementation.
- Token count is a proxy. A syntax that is cheap but unfamiliar may cost more
  overall through failed generations and repair cycles. Instruction tokens
  (teaching the syntax) are not counted.
- Baseline layouts approximate the standard formatters by hand; they were not
  produced by running rustfmt, clang-format or black.
- The counts predate decision 0016 (2026-12-19), under which canonical
  Tamp drops the parentheses around products in sums. They were not
  remeasured, so they slightly overstate Tamp's cost on programs that
  mix `+` and `*`.

# Study 1: four more tokenizer families (2026-12-18)

## Question

Do study 0's results hold for tokenizer families that group digits
differently, and is the GGUF reconstruction of `qwen3` exact?

## Tokenizers

The two of study 0, and four more, run from their published form:

| label | source | family | vocab |
|---|---|---|---|
| `qwen3` | as in study 0 (reconstructed from GGUF) | byte-level BPE, single digits | 151,936 |
| `gemma4` | as in study 0 (reconstructed from GGUF) | SentencePiece-style BPE, single digits | 262,144 |
| `o200k` | OpenAI `o200k_base` through `tiktoken` 0.14.0 | byte-level BPE, digits in groups of up to 3 | 200,019 |
| `cl100k` | OpenAI `cl100k_base` through `tiktoken` 0.14.0 | byte-level BPE, digits in groups of up to 3 | 100,277 |
| `deepseek_v3` | `deepseek-ai/DeepSeek-V3` `tokenizer.json` (Hugging Face, sha256 `621ac2e32d0dba65...`) | byte-level BPE, digits in groups of up to 3 | 128,815 |
| `mistral_nemo` | `mistralai/Mistral-Nemo-Instruct-2407` `tokenizer.json` (Hugging Face, sha256 `e11c71726323d33d...`) | byte-level BPE (Tekken), single digits | 131,072 |

Each file's digest (or, for `tiktoken`, a digest of the vocabulary) is in
the `tokenizer_sha256_16` column of the results. Not measured: Llama 3 and
Gemma's upstream tokenizers (their Hugging Face repositories require
accepting a licence) and Anthropic's (only reachable through a hosted API).

## Reconstruction check

`tools/compare_tokenizers.py` encodes every program of every corpus file,
every corpus file whole, and twelve extra strings (long numbers, whitespace
runs and `\r\n`, contractions in mixed case, accented, CJK, Greek and
Cyrillic text, emoji) with two tokenizers and compares the token ids.
`qwen3` (reconstructed) against the upstream `Qwen/Qwen3-4B`
`tokenizer.json` (sha256 `aeb13307a71acd8f...`): 122 texts, 9,174
tokens, **no difference**. The upstream file was not used for the counts
below because it gives the same ones. `gemma4` remains checked only by
round-trip decoding.

## Reproduce

```
pip install tokenizers tiktoken
# Upstream tokenizer.json files from huggingface.co/<repo>/resolve/main/tokenizer.json
# into .cache/hf/<owner>_<repo>/tokenizer.json.
python tools/compare_tokenizers.py .cache/qwen3.json .cache/hf/Qwen_Qwen3-4B/tokenizer.json
TIKTOKEN_CACHE_DIR=.cache/tiktoken python tools/measure.py --out study1-tokens.csv \
    qwen3=.cache/qwen3.json gemma4=.cache/gemma4.json \
    o200k=tiktoken:o200k_base cl100k=tiktoken:cl100k_base \
    deepseek_v3=.cache/hf/deepseek-ai_DeepSeek-V3/tokenizer.json \
    mistral_nemo=.cache/hf/mistralai_Mistral-Nemo-Instruct-2407/tokenizer.json
```

Run with only `qwen3` and `gemma4`, the extended `measure.py` reproduces
study 0's `results/tokens.csv` exactly. Raw counts:
[results/study1-tokens.csv](results/study1-tokens.csv); summary:
[results/study1-summary.md](results/study1-summary.md).

## Results

Tokens relative to Rust (totals over the ten programs are in the summary):

| representation | qwen3 | gemma4 | o200k | cl100k | deepseek_v3 | mistral_nemo |
|---|---|---|---|---|---|---|
| ablation_a_wordtypes | 0.57 | 0.61 | 0.60 | 0.60 | 0.60 | 0.59 |
| ablation_a_noarrow | 0.64 | 0.68 | 0.63 | 0.63 | 0.62 | 0.67 |
| **cand_a_compact** | **0.66** | **0.68** | **0.64** | **0.64** | **0.64** | **0.67** |
| cand_prefix_call | 0.73 | 0.77 | 0.72 | 0.71 | 0.74 | 0.76 |
| cand_positional | 0.76 | 0.69 | 0.75 | 0.75 | 0.73 | 0.76 |
| python | 0.80 | 0.77 | 0.83 | 0.83 | 0.83 | 0.79 |
| cand_s_expr | 0.83 | 0.74 | 0.82 | 0.82 | 0.84 | 0.83 |
| cand_a_block | 0.98 | 0.99 | 0.98 | 0.98 | 0.98 | 0.98 |
| rust | 1.00 | 1.00 | 1.00 | 1.00 | 1.00 | 1.00 |
| c | 1.14 | 1.20 | 1.12 | 1.12 | 1.12 | 1.14 |

## Observations

1. **Candidate A's advantage holds across all six tokenizers:** 0.64-0.68
   of Rust's tokens. Candidate A and its ablations are the cheapest forms,
   and the multi-line layout, Rust and C the costliest, in the same order
   on every tokenizer; the forms in between (prefix calls, positional,
   Python, S-expressions) change places from one tokenizer to another.
2. **Layout still dominates.** The multi-line layout of the same grammar
   costs 1.45-1.53 times the compact one on every tokenizer, and is within
   2% of Rust.
3. **Digit grouping decides the word-types ablation.** The three
   single-digit tokenizers encode `i64` as `i`, `6`, `4`; `o200k`,
   `cl100k` and `deepseek_v3` as `i`, `64`. Spelling types as words
   (`int`) saves 10-12% on the first group (qwen3 12.3%, gemma4 10.3%,
   mistral_nemo 11.9%) and 6.5-6.6% on the second. The saving is real on
   every tokenizer but halves where digits are grouped; it remains
   recorded and not acted on, since it would also lose the width in the
   type's name.
4. **Dropping `->` saves 0.2-2.5%**, within corpus noise, as in study 0.

## Threats to validity

- The corpus is unchanged: ten small programs by the experimenter.
- `gemma4`'s reconstruction is not checked against its upstream tokenizer.
- Six tokenizers from five families; Llama 3 and Anthropic's are missing.
- Token count remains a proxy for cost; it says nothing about whether
  models write the syntax correctly (research question 2).
