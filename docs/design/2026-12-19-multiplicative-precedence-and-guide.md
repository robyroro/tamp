# Design: multiplicative before additive, and a revised guide (2026-12-19)

Status: approved, not yet implemented.

## Why

In the generation pilot ([research/generation](../../research/generation/README.md))
grouping errors (`TAMP-E0202`) were the most common Tamp error for two of
the three models, and H3 is not supported. All 27 attempts that failed
with a grouping error failed on the same pair: an additive and a
multiplicative operator in one chain (the first grouping error of each
attempt: 13 `a*b+c`, 7 `a+b*c`, 6 `a+b/c`, 2 `a+b%c`). None involved
bitwise operators, shifts, `&&`/`||` or chained comparisons.

Decision 0003 says the syntax decision is reopened if generation accuracy
contradicts it. This design reopens only the arithmetic part.

## The rule

- Multiplicative operators `* / % *%` bind tighter than additive
  operators `+ - +% -%`. Each level is left-associative:
  `a+b*c` is `a+(b*c)`, `a*b-c*d` is `(a*b)-(c*d)`, `a-b-c` is `(a-b)-c`,
  `a*b/c` is `(a*b)/c`.
- Every other rule is unchanged:
  - `&`, `|`, `^` and the shifts `<< >>` each form a group of their own
    and do not mix with each other or with additive or multiplicative
    operators without parentheses: `a&b+1`, `a*b<<2` and `a+b*c&d` stay
    `TAMP-E0202`, with the same message format and the same two
    suggested groupings.
  - Comparisons do not chain (`TAMP-E0203`).
  - `&&` and `||` do not mix (`TAMP-E0204`).
  - Unary operators bind tighter than any binary operator, indexing
    tighter than unary.
- Programs that were valid stay valid and mean the same: the change only
  accepts programs that were errors.

## Changes

### Compiler (`tamp-syntax`)

- `parser.rs`, `arith`: parse an arithmetic chain on two levels. A term is
  `unary ( mulop unary )*`; an additive chain is `term ( addop term )*`.
  A chain that starts with a bitwise or shift operator keeps today's
  single-group loop over unary operands. An operator of another group
  after any chain is `TAMP-E0202`, as now; the message names the chain it
  follows (`*,/,%`, `+/-`, `&`, ...). In `a+b*c&d` the chain is the
  additive one.
- The two suggestions stay: parenthesize the whole chain so far, or the
  chain's last unary operand with what follows. For `a+b*c&d` they are
  `(a+b*c)&d` and `a+b*(c&d)`; both must parse.
  `grouping_suggestions_are_well_formed` covers the new cases.
- `printer.rs`, `needs_parens`: a multiplicative child of an additive
  parent needs no parentheses on either side. An additive child of a
  multiplicative parent does. A child of the same group on the right side
  still does. The canonical form stays the minimum parentheses that
  preserve the tree, so `tamp fmt` now prints `a+(b*c)` as `a+b*c`.
- The AST, sema, IR, interpreter and backend are unchanged.

### Tests

- `tests/programs/reject/mixed_ops.tamp`: becomes a mix that is still an
  error (`a&b+1`); a second reject program covers `a*b<<2`.
- A new `tests/programs/run/precedence.tamp` prints the values of
  `a+b*c`, `a*b+c`, `a-b*c`, `a*b-c*d`, `a+b/c`, `a-b%c`, `a+%b*%c` and
  `a-b-c` for fixed inputs, with expected output computed independently
  (by hand, checked with Python).
- Parser unit tests: the tree of each form above, and errors for the
  forms that stay errors.
- Printer unit tests: canonical output of each form, the formatter
  fixpoint, and round-trip (canonical form reparses to the same tree).
- The existing suite (golden programs, reject corpus, differential tests,
  determinism) passes unchanged apart from the files above. The
  differential generator, which parenthesizes everything, is not changed.

### Documentation

- New decision record `docs/decisions/0016-multiplicative-precedence.md`:
  context (the pilot figures above), the rule, the options considered
  (keep the rule and change only the guide; change the rule and the
  guide; both in two measured steps), consequences. Decision 0003 is
  marked "partly superseded by 0016" and not otherwise edited; the
  decisions table is updated.
- `SPECIFICATION.md`: the grammar (`arith`) and §2.1.
- `docs/specification/diagnostics.md`: examples that use `a+b*c` as an
  error.
- `README.md`: the "No precedence table to remember" item.
- `CHANGELOG.md`: a language change entry.
- The tokenization studies keep their figures, measured under the old
  rule; their README notes that canonical Tamp now needs fewer
  parentheses and that the counts were not remeasured.

### Guide (`research/generation/guide_tamp.md`)

- A short "Common mistakes" section near the top, drawn from the pilot's
  errors:
  - assigning to a `let` local (use `var`);
  - Rust forms that do not exist: `let mut`, `+=` and other compound
    assignment, method calls such as `.len()`, `as` casts, literal
    suffixes such as `1u64`, `println!`;
  - redeclaring a visible name (no shadowing), and declaring `_`;
  - the remaining grouping rule, with one wrong and one corrected line.
- The operator paragraph states the new rule.
- Its size is measured with the same tokenizers as before (816 tokens on
  Qwen3, 785 on `o200k_base`) and reported.
- `run.py` records the SHA-256 of the guide in every Tamp result line,
  so later runs say which guide they used.

### Measurement

After the compiler and guide changes, the pilot is rerun on the same
three models, tasks, prompts, seeds and settings, into a new result file
(`results/<date>-pilot-guide2.jsonl`). About four hours on the user's
machine (23 minutes, one hour, 2.7 hours), run in the background. The
generation README gets a section comparing the two runs; the old results
are not changed. H3 in `research/README.md` is updated from the new
figures. Because rule and guide change together, the comparison measures
their combined effect; the section says so.

## Out of scope

Remeasuring the tokenization studies; changing the differential
generator; the repair experiment on the new rule; hosted models.
