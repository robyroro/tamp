# Generation accuracy, pilot (research question 2)

Status: pilot on two small local models. It tests the experiment's method
and gives first numbers; it is too small to answer the question.

## Question

Do models write correct Tamp more or less often than Rust or Python, given
the same task and instructions? Does the grouping rule (no implicit
precedence between operator groups) cause errors (H3)?

## Method

- **Tasks.** 26 small problems ([tasks.json](tasks.json)), each described
  once in English: arithmetic, primes, digit manipulation, sorting, a
  small dynamic program, a hash with wrapping arithmetic, one
  floating-point sum, calendar arithmetic. The output is one or more
  numbers, one per line, because Tamp has no strings. Every task has a
  reference solution in Python and in Tamp ([references/](references/));
  both print the same output, and the Python one defines the expected
  output.
- **Prompts.** The same system message for every language ("You are a
  careful programmer. You write complete, correct programs.") and the same
  user message: the task, then "Write a complete {language} program that
  computes the answer and prints it to standard output, one value per
  line, with nothing else in the output. Do not hard-code the answer.
  Reply with the whole program in one fenced code block." Rust adds "Use
  only the standard library; the program is compiled with rustc as a
  single file", Python "Use only the standard library". For Tamp the
  system message also holds the language guide
  ([guide_tamp.md](guide_tamp.md)), since models have not seen Tamp: 816
  tokens on the Qwen3 tokenizer (785 on `o200k_base`), against 13 for the
  other languages. The user message averages 107 tokens.
- **Scoring.** [run.py](run.py) takes the first fenced code block of the
  reply, builds and runs it, and compares standard output (line endings
  and trailing spaces normalized) with the expected output. Tamp runs
  with `tamp run` (default optimization, checked arithmetic); Rust is
  compiled with `rustc --edition 2021` without `-O`, so integer overflow
  panics as Tamp traps; Python runs with `python -I`. Timeouts: 120 s to
  compile, 60 s to run. Outcomes: `correct`, `wrong_output`,
  `runtime_error` (a trap, panic or exception, including Python syntax
  errors), `compile_error`, `timeout`, `no_code` (no code in the reply,
  the reply cut off by the token limit before any code, or a reply the
  server stopped because it repeated itself). One attempt per request: no
  repair loop (that is research question 3).
- **Self-test.** Every reference solution, wrapped as a model reply,
  scores `correct`, and programs with a grouping error, a trap, a wrong
  output, a Rust type error, a Rust overflow panic, a Python exception
  and an endless loop score as expected.

```
python -I research/generation/run.py --model qwen2.5:7b --samples 3 --out results/<name>.jsonl
python -I research/generation/run.py --model qwen3:4b --samples 1 --max-tokens 16384 --out results/<name>.jsonl
python -I research/generation/summarize.py results/<name>.jsonl
python -I research/generation/grouping_repair.py results/<name>.jsonl
```

[grouping_repair.py](grouping_repair.py) estimates what the grouping rule
cost: for each Tamp attempt that failed with a grouping error, it applies
the compiler's suggested parentheses that match conventional precedence
(`*` over `+` over shifts over `&` over `^` over `|`, `&&` over `||`),
repeating until no grouping error is left, then builds, runs and scores
the program as `run.py` does.

`run.py` talks to any OpenAI-compatible chat API (`--api`, default a
local Ollama server). The result files hold every reply and its outcome.

**Generated programs run on the machine with the user's rights**, with
only a timeout as protection. Tamp programs can only compute and print;
Rust and Python programs could do anything.

## Pilot (2026-12-18)

Models through Ollama 0.40.23 on Windows 11 (Ryzen 5 3600, Radeon RX 6600
XT, 32 GB): `qwen2.5:7b` (845dbda0ea48), 3 samples per task and language,
and `qwen3:4b` (359d7dd4bcda), a reasoning model whose thinking cannot be
turned off, 1 sample with a 16,384-token limit. Temperature 0.7, seed =
sample number. Results:
[results/2026-12-18-pilot.jsonl](results/2026-12-18-pilot.jsonl). The
file also holds 17 `api_error` records from a moment when the server was
not running; they hold no reply, the summaries ignore them and the
attempts were made again.

Correct (share of attempts):

| model | Tamp | Rust | Python |
|---|---|---|---|
| qwen2.5:7b | 32% (25/78) | 63% (49/78) | 88% (69/78) |
| qwen3:4b | 23% (6/26) | 54% (14/26) | 81% (21/26) |

Outcomes:

| model | language | correct | wrong output | runtime error | compile error | timeout | no code |
|---|---|---|---|---|---|---|---|
| qwen2.5:7b | Tamp | 25 | 2 | 1 | 48 | 0 | 2 |
| qwen2.5:7b | Rust | 49 | 10 | 5 | 13 | 1 | 0 |
| qwen2.5:7b | Python | 69 | 9 | 0 | 0 | 0 | 0 |
| qwen3:4b | Tamp | 6 | 0 | 2 | 17 | 0 | 1 |
| qwen3:4b | Rust | 14 | 2 | 2 | 8 | 0 | 0 |
| qwen3:4b | Python | 21 | 0 | 4 | 0 | 0 | 1 |

Both models write correct Tamp less often than Rust, and Rust less often
than Python. Tamp fails almost only at compile time (65 of the 73 Tamp
failures); once a Tamp program compiles, it is usually right (31 of 36).

Tamp compile errors, by code (attempts in which the code occurs):

| code | meaning | qwen2.5:7b | qwen3:4b |
|---|---|---|---|
| TAMP-E0202 | operator groups mixed without parentheses | 20 | 3 |
| TAMP-E0201 | other syntax error | 16 | 11 |
| TAMP-E0405 | assignment to a `let` local | 8 | 1 |
| TAMP-E0101/E0102/E0103 | character or number the lexer rejects | 5 | 6 |
| other | | 6 | 1 |

What the errors look like in the replies:

- **Grouping (H3).** The conventional forms: `sum + i * i`, `3 * n + 1`,
  `sum+n%10`, `sum+n/i`, `reversed*10+n`, `c[i][j]+a[i][k]*b[k][j]`. The
  guide states the rule and shows a correct example; `qwen2.5:7b` broke
  it in 20 of 78 Tamp attempts.
- **Rust habits.** `let mut` instead of `var` (the most common syntax
  error of `qwen2.5:7b`), tuple return types, `.len()` and other method
  calls (the `.` is a lexer error), `as f64` casts, `1u64` suffixes,
  `println!`, `+=`, assigning to a `let` local.
- **Other languages.** `2**6`, `function`, `x in [4,6,9,11]`,
  `[1, 2, 3; 4, 5, 6]`.
- **No code** (`qwen3:4b`). Three Tamp replies held prose and no code
  block, so the harness compiled the prose; a few code blocks held `≤`
  or `→`.

What the grouping rule cost ([grouping_repair.py](grouping_repair.py)):

| model | attempts with grouping errors | compile after repair | correct after repair |
|---|---|---|---|
| qwen2.5:7b | 20 | 12 | 10 |
| qwen3:4b | 3 | 3 | 3 |

So the rule cost `qwen2.5:7b` at most 10 correct programs out of 78
(32% would have been 45%) and `qwen3:4b` 3 out of 26 (23% would have
been 35%): a real cost, and the largest single cause of Tamp failures for
the 7B model, but removing it would still leave Tamp clearly behind Rust.
The 8 programs that still fail after the repair had further errors that
the first grouping error had hidden, since the parser stops at it
(assignments to `let` locals, array returns, nested arrays). The repair
shows an upper bound: a model that had applied the rule might also have
written different code elsewhere.

Other observations:

- `sundays` (months beginning on a Sunday, 1901–2000) failed in every
  language and attempt: answers from 148 to 178 (expected 171), one
  correct number printed with a label. The task text is complete; the
  models get the calendar arithmetic wrong.
- Rust fails more than expected for such small programs: type
  mismatches between integer types, borrowing errors, and integer
  overflow, which panics in a debug build (all 7 Rust runtime errors:
  `fact_mod`, `fib50`, `isqrt`). Tamp's checked arithmetic would trap on
  the same programs.
- Cost. The Tamp guide makes the Tamp prompt 7× longer (918 against 133
  prompt tokens for Rust, `qwen2.5:7b`); the Tamp replies are shorter
  (154 against 218 completion tokens). For one short program the guide
  costs more than the compact syntax saves. `qwen3:4b` spent about 5,200
  completion tokens per attempt in every language, almost all of it
  thinking, so its cost does not depend on the language.
- Time: 23 minutes for `qwen2.5:7b` (234 attempts), 2.2 hours for
  `qwen3:4b` (78 attempts).

Conclusion for the pilot: with a rules-only guide, small models write
correct Tamp at roughly half the Rust rate. The grouping rule (H3) is the
largest single cause for one of the two models but explains less than
half of the gap; most of the rest is models writing Rust-like or
non-ASCII code that Tamp rejects. Next steps: larger and hosted models,
more samples, a guide with more examples, and research question 3 (do
the diagnostics let a model repair these errors in one round).

## Threats to validity

- Two small local models (4B and 7B parameters), one of them a reasoning
  model; larger models may behave differently, in either direction.
- 26 tasks written by the experimenter, all numeric; the expected output
  is unambiguous, but some prompts could be read in more than one way
  (a wrong output can be a misreading rather than a bug).
- The Tamp guide is the only Tamp the models see. A different guide, or
  examples instead of rules, could change the Tamp results more than
  anything else measured here.
- One attempt per task and language, scored on output only: a program
  that hard-codes the answer scores `correct`.
