# 0016: Multiplicative operators bind tighter than additive ones

Status: accepted (2026-12-19). Supersedes the arithmetic part of 0003's
grouping rule.

## Context

Decision 0003 gave Tamp no implicit precedence between operator groups,
so `a+b*c` was an error, and said the choice would be reopened if
measurements of generation accuracy contradicted it.

The generation pilot (research/generation, 2026-12-18) did. Grouping
errors were the most common Tamp error for two of the three models, and
H3 (explicit grouping does not reduce first-attempt correctness) is not
supported. All 27 attempts that failed with a grouping error failed on
an additive and a multiplicative operator in one chain (counting the
first grouping error of each attempt: 13 `a*b+c`, 7 `a+b*c`, 6 `a+b/c`,
2 `a+b%c`). None mixed bit operators, shifts, `&&` with `||`, or chained
comparisons, which are the cases where C's precedence table misleads.

## Options

1. Keep the rule and explain it better in the model guide.
2. Let multiplication bind tighter than addition, keep every other rule,
   and revise the guide.
3. Do both in two measured steps, to separate their effects.

## Decision

Option 2. `* / % *%` bind tighter than `+ - +% -%`; each level is
left-associative. `&`, `|`, `^` and the shifts each remain a group of
their own that mixes with no other operator without parentheses;
comparisons still do not chain; `&&` and `||` still do not mix.
The canonical form keeps the minimum parentheses, so `tamp fmt` prints
`a+(b*c)` as `a+b*c`.

Option 1 would leave the most common error in place for the sake of a
rule that, in the pilot, only ever caught the one precedence everyone
already knows. Option 3 would tell the two effects apart, at the cost of
a second four-hour run; the rerun measures their combined effect and
says so.

## Consequences

- Every program that was valid stays valid with the same meaning; only
  programs that were errors are newly accepted.
- Canonical Tamp needs fewer parentheses. The tokenization studies were
  measured under the old rule and are not remeasured.
- `TAMP-E0202` remains for every other mix, with the same message
  format and the same two suggested groupings.
- "No precedence table to remember" becomes "one precedence rule to
  remember", the one taught in school.
