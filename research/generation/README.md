# Generation accuracy and repair, pilot (research questions 2 and 3)

Status: pilot on three small local models, and a first repair run on two
of them. It tests the experiments' method and gives first numbers; it is
too small to answer the questions.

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
  other languages. The revised guide of 2026-12-19 (decision 0016, with a
  section of common mistakes) makes it 1,023 tokens (985 on
  `o200k_base`). The user message averages 107 tokens.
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
python -I research/generation/run.py --model qwen2.5:7b --context 4096 --max-tokens 2048 --samples 3 --out results/<name>.jsonl
python -I research/generation/run.py --model qwen3-4b-ctx20k --context 20480 --max-tokens 16384 --out results/<name>.jsonl
python -I research/generation/run.py --model gemma4-26b-a4b-ctx8k --context 8192 --max-tokens 4096 --reasoning-effort none --out results/<name>.jsonl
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

Three local models through Ollama 0.40.23 on Windows 11 (Ryzen 5 3600,
Radeon RX 6600 XT with 8 GB, 32 GB RAM), temperature 0.7, seed = sample
number:

| model | what it is | context | samples |
|---|---|---|---|
| `qwen2.5:7b` | Qwen2.5 7B instruct (845dbda0ea48) | 4,096 (server default) | 3 |
| `qwen3-4b-ctx20k` | `qwen3:4b` (359d7dd4bcda), a reasoning model, with `num_ctx 20480` | 20,480 | 1 |
| `gemma4-26b-a4b-ctx8k` | Gemma 4 26B-A4B instruct, Q4_K_M GGUF from lmstudio-community, with `num_ctx 8192`, thinking off (`--reasoning-effort none`) | 8,192 | 1 |

Results: [results/2026-12-18-pilot.jsonl](results/2026-12-18-pilot.jsonl).
No attempt used more tokens than its context (largest: 1,699, 16,483 and
1,930). The two variants are Ollama models made from a Modelfile
(`FROM qwen3:4b` or `FROM <path to the GGUF>`, then `PARAMETER num_ctx
<n>`); `ollama ps` shows the context a loaded model has. `qwen2.5:7b` ran
before `run.py` had `--context`, with `--max-tokens 8192`; the command
above is what the check now asks for.

A first run of `qwen3:4b` at the server's default context of 4,096 tokens
was discarded: its thinking (about 5,000 tokens per attempt) overflowed
the context in 59 of 77 attempts, and Ollama then dropped the start of
the conversation, guide and task included, and went on generating. Since
then `run.py` takes the context length (`--context`), refuses settings
where the reply cannot fit, and records an overflowing attempt as
`context_overflow`, which is not scored. Gemma was run without thinking
because on this machine it generates 5-7 tokens per second.

Correct (share of attempts):

| model | Tamp | Rust | Python |
|---|---|---|---|
| qwen2.5:7b | 32% (25/78) | 63% (49/78) | 88% (69/78) |
| qwen3-4b-ctx20k | 58% (15/26) | 65% (17/26) | 92% (24/26) |
| gemma4-26b-a4b-ctx8k | 85% (22/26) | 85% (22/26) | 96% (25/26) |

Outcomes:

| model | language | correct | wrong output | runtime error | compile error | timeout | no code |
|---|---|---|---|---|---|---|---|
| qwen2.5:7b | Tamp | 25 | 2 | 1 | 48 | 0 | 2 |
| qwen2.5:7b | Rust | 49 | 10 | 5 | 13 | 1 | 0 |
| qwen2.5:7b | Python | 69 | 9 | 0 | 0 | 0 | 0 |
| qwen3-4b-ctx20k | Tamp | 15 | 0 | 1 | 10 | 0 | 0 |
| qwen3-4b-ctx20k | Rust | 17 | 0 | 2 | 7 | 0 | 0 |
| qwen3-4b-ctx20k | Python | 24 | 1 | 0 | 0 | 0 | 1 |
| gemma4-26b-a4b-ctx8k | Tamp | 22 | 0 | 0 | 4 | 0 | 0 |
| gemma4-26b-a4b-ctx8k | Rust | 22 | 2 | 0 | 2 | 0 | 0 |
| gemma4-26b-a4b-ctx8k | Python | 25 | 1 | 0 | 0 | 0 | 0 |

The gap between Tamp and Rust shrinks as the model gets stronger: 31
points for `qwen2.5:7b`, 8 for `qwen3:4b`, none for Gemma. With 26
attempts per cell for the last two models, a difference of 8 points is
two programs and within the noise. Python is ahead for every model.

Tamp fails almost only at compile time (62 of 68 Tamp failures). Once a
Tamp program compiles, it is almost always right (62 of 66); no compiled
Tamp program printed a wrong answer for the two stronger models.

Tamp compile errors, by code (attempts in which the code occurs):

| code | meaning | qwen2.5:7b | qwen3 | Gemma |
|---|---|---|---|---|
| TAMP-E0202 | operator groups mixed without parentheses | 20 | 6 | 1 |
| TAMP-E0405 | assignment to a `let` local | 8 | 3 | 1 |
| TAMP-E0303 | declaration shadows a visible name | 0 | 0 | 2 |
| TAMP-E0304 | `_` or another reserved name declared | 0 | 1 | 0 |
| TAMP-E0201 | other syntax error | 16 | 0 | 0 |
| TAMP-E0101/E0102/E0103 | character or number the lexer rejects | 5 | 0 | 0 |
| other | | 6 | 0 | 0 |

What the errors look like in the replies:

- **Grouping (H3).** The conventional forms: `sum + i * i`, `3 * n + 1`,
  `reversed*10+n`, `sum + 1.0 / f64(...)`, `m[r*3+c]`,
  `c[i][j]+a[i][k]*b[k][j]`. The guide states the rule and shows a
  correct example. It is the most common Tamp error of both Qwen models.
- **`let` versus `var`.** Assigning to a `let` local (`low = mid + 1`,
  `n = n >> 1`): all three models.
- **Rules other languages lack.** Gemma's two shadowing errors and
  `qwen3`'s `for _ in 0..48`.
- **Rust habits** (`qwen2.5:7b` only). `let mut` instead of `var` (its
  most common syntax error), tuple return types, `.len()` and other
  method calls (the `.` is a lexer error), `as` casts, `1u64` suffixes,
  `println!`, `+=`, `x in [4,6,9,11]`.

What the grouping rule cost ([grouping_repair.py](grouping_repair.py)):

| model | attempts with grouping errors | correct after repair | Tamp correct before, after | Rust |
|---|---|---|---|---|
| qwen2.5:7b | 20 | 10 | 32%, 45% | 63% |
| qwen3-4b-ctx20k | 6 | 6 | 58%, 81% | 65% |
| gemma4-26b-a4b-ctx8k | 1 | 1 | 85%, 88% | 85% |

The rule costs correct programs for every model, most for the two Qwen
models. For `qwen3:4b` the repaired programs would put Tamp ahead of
Rust. Every grouping error the stronger two models made is repaired by
one of the compiler's own two suggestions and the program is then
correct; for `qwen2.5:7b` 8 of the 20 attempts had further errors the
first grouping error had hidden. The repair is an upper bound: a model
that had applied the rule might also have written different code
elsewhere.

Other observations:

- Scoring is strict about the format. Two tasks lost answers that were
  right: `collatz_longest` printed as `6171 261` on one line instead of
  two (Gemma's Rust and Python), `basel` printed with fewer digits
  (`qwen3`'s Python).
- `sundays` (months beginning on a Sunday, 1901-2000) failed for
  `qwen2.5:7b` in all nine attempts (Rust and Python answers from 148 to
  5218, expected 171) and succeeded in every language for the other two
  models.
- Rust fails more than expected for such small programs: integer
  overflow, which panics in a debug build (`fact_mod`, `fib50`,
  `isqrt`; Tamp's checked arithmetic traps on the same programs), type
  mismatches between integer types, methods on literals of unknown type
  (E0689), borrowing errors.
- Cost. The Tamp guide makes the Tamp prompt about 7 times longer (918
  against 133 prompt tokens for Rust, `qwen2.5:7b`). Without thinking,
  the Tamp replies are about as long as the Rust ones (154 against 218
  completion tokens for `qwen2.5:7b`, 376 against 321 for Gemma, which
  explains more in prose). `qwen3:4b` spent about 6,000 completion tokens
  per attempt, almost all of it thinking, in every language. For one
  short program the guide costs more than the compact syntax saves.
- Time: 23 minutes for `qwen2.5:7b` (234 attempts), 58 minutes for
  Gemma and 2.7 hours for `qwen3:4b` (78 attempts each).

Conclusion for the pilot: with a rules-only guide, the stronger the
model, the closer Tamp comes to Rust; for Gemma 4 26B the two are equal.
H3 is not supported: the grouping rule is the most common Tamp error for
two of the three models and cost each of them correct programs. But its
errors are mechanical, and the compiler's own suggestions repair all of
them for the two stronger models, which makes research question 3
(repair from diagnostics) the natural next experiment. Also next: more
samples for the two models run once, hosted models, and a guide that
puts the grouping rule and `let`/`var` up front.

## Repair (research question 3, 2026-12-18)

### Question

When a program fails to build or run, does showing the model what the
toolchain reported lead it to a correct program? For Tamp, do the JSON
diagnostics, with byte spans and machine-applicable edits, help more than
the readable ones?

### Method

[repair.py](repair.py) starts from every Tamp and Rust attempt in the
pilot results that failed to build or run (`compile_error`,
`runtime_error`, `timeout`). It continues the same conversation: the
original prompt and reply, then a message with the toolchain's report,
asking for the whole corrected program. The new program is scored as
`run.py` scores it; while it still fails to build or run, the new report
goes back, up to three rounds. A program that runs and prints a wrong
answer ends the chain, so the model never sees the expected output.

Conditions:

- **Tamp, human**: `tamp check` with its default, readable diagnostics.
- **Tamp, json**: `tamp check --diagnostics=json`, with one sentence
  saying what the offsets and edits mean.
- **Rust, human**: rustc's readable diagnostics, as a baseline.

A runtime failure is reported the same way in every condition: standard
error and exit status. Each failed Tamp attempt is repaired once per
format, with the same seeds (sample number times 100 plus the round), so
the two Tamp conditions differ only in the report. Programs are built
under relative names, so the reports hold no paths of this machine.

```
python -I research/generation/repair.py --from results/2026-12-18-pilot.jsonl --model qwen2.5:7b --context 4096 --max-tokens 1024 --out results/<name>.jsonl
python -I research/generation/repair.py --from results/2026-12-18-pilot.jsonl --model gemma4-26b-a4b-ctx8k --context 8192 --max-tokens 4096 --reasoning-effort none --out results/<name>.jsonl
python -I research/generation/summarize_repair.py results/2026-12-18-pilot.jsonl results/<name>.jsonl
```

The context and token limits above are the ones recorded in the result
file. Gemma's replies (about 110 completion tokens each) show that it ran
without thinking, as in the pilot.

### Run

Results: [results/2026-12-18-repair.jsonl](results/2026-12-18-repair.jsonl),
119 chains, temperature 0.7.

- `qwen2.5:7b`: complete. 49 failed Tamp attempts (each in both formats)
  and 19 failed Rust attempts.
- `gemma4-26b-a4b-ctx8k`: incomplete. Only `sum_squares` was run, one of
  its four failed Tamp attempts. The other three (`fib50`, `isqrt`,
  `matmul3`) and its two Rust build failures (`triangle_divisors`,
  `popcount_total`) were not.
- `qwen3:4b`: not run.

Three `qwen2.5:7b` chains in the JSON condition (`matmul3`, `sundays`,
`knapsack`) outgrew the 4,096-token context by the third round and ended
as `context_overflow`. They count as not repaired below.

### Results

Failed programs repaired (cumulative) and how the rest ended:

| model | condition | chains | round 1 | by round 2 | by round 3 | wrong output | still failing |
|---|---|---|---|---|---|---|---|
| qwen2.5:7b | Tamp, human | 49 | 18 (36%) | 22 (44%) | 24 (48%) | 1 | 24 |
| qwen2.5:7b | Tamp, json | 49 | 13 (26%) | 18 (36%) | 18 (36%) | 0 | 31 |
| qwen2.5:7b | Rust, human | 19 | 5 (26%) | 10 (52%) | 12 (63%) | 3 | 4 |
| gemma4-26b-a4b-ctx8k | Tamp, human | 1 | 1 | 1 | 1 | 0 | 0 |
| gemma4-26b-a4b-ctx8k | Tamp, json | 1 | 1 | 1 | 1 | 0 | 0 |

Repaired by round 3, by the first error of the failed program
(`qwen2.5:7b`):

| condition | grouping only | other compile error | runtime failure |
|---|---|---|---|
| Tamp, human | 13/18 | 11/30 | 0/1 |
| Tamp, json | 9/18 | 9/30 | 0/1 |
| Rust, human | - | 9/13 | 3/6 |

Correct share of all `qwen2.5:7b` attempts, once repairs are counted:

| condition | first attempt | up to 1 round | up to 3 rounds |
|---|---|---|---|
| Tamp, human | 32% (25/78) | 55% (43/78) | 62% (49/78) |
| Tamp, json | 32% (25/78) | 48% (38/78) | 55% (43/78) |
| Rust, human | 62% (49/78) | 69% (54/78) | 78% (61/78) |

The pilot table shows Rust at 63% (49/78); 62% here is the same count,
rounded down by `summarize_repair.py`.

The first report, mean size:

| model | condition | report characters | prompt tokens of the first repair request |
|---|---|---|---|
| qwen2.5:7b | Tamp, human | 455 | 1,231 |
| qwen2.5:7b | Tamp, json | 989 | 1,382 |
| qwen2.5:7b | Rust, human | 548 | 516 |

### What it shows

- Repair helps Tamp more than Rust in absolute terms: for `qwen2.5:7b`
  the gap to Rust goes from 30 points on the first attempt to 16 after
  three rounds with readable diagnostics. Rust still ends ahead.
- The JSON diagnostics did worse than the readable ones, at every round
  and for both kinds of compile error, while being about twice as long.
  Leaving out the three chains that overflowed the context, JSON repairs
  18 of 46 (39%) against 24 of 49 (49%) for the readable format, so the
  overflow does not explain the difference. For this model, the format
  meant for tools did not help the model repair its programs, and H4
  ([research questions](../README.md)) is not supported.
- Grouping errors are the easiest to repair from the report (13 of 18
  with readable diagnostics), as the mechanical repair in the pilot
  suggested; other compile errors much less so (11 of 30).
- Gemma's single chain says nothing about the stronger models.

Next: finish the Gemma run and run `qwen3:4b` (with a context large
enough for its thinking plus three rounds of reports); try a JSON report
reduced to the message and the suggested edits, to separate format from
length; more samples.

## Threats to validity

- Three local models (4B, 7B and 26B parameters, the last a mixture of
  experts with 4B active), quantized; hosted frontier models may behave
  differently. Two of them were sampled once per task and language, so
  each of their cells rests on 26 attempts.
- Gemma ran without thinking, `qwen3:4b` with it (it cannot be turned
  off); the two are not comparable as reasoning setups.
- 26 tasks written by the experimenter, all numeric; the expected output
  is unambiguous, but some prompts could be read in more than one way
  (a wrong output can be a misreading rather than a bug).
- The Tamp guide is the only Tamp the models see. A different guide, or
  examples instead of rules, could change the Tamp results more than
  anything else measured here.
- One attempt per task and language, scored on output only: a program
  that hard-codes the answer scores `correct`.
- Repair: one chain per failed attempt, and in practice one model, since
  the Gemma run is incomplete. The JSON reports are longer, so that
  condition also tests a longer context; with 4,096 tokens three of its
  chains ran out of room. The JSON note to the model is one sentence; a
  different explanation of the format could change the result.
