# Multiplicative before additive, and a revised guide: implementation plan

Design: [2026-12-19-multiplicative-precedence-and-guide.md](2026-12-19-multiplicative-precedence-and-guide.md).
Steps use checkboxes (`- [ ]`) so progress can be tracked in this file.

**Goal:** `* / % *%` bind tighter than `+ - +% -%`, every other grouping
rule stays, the model guide gets a common-mistakes section, and the
generation pilot is rerun to measure the two together.

**Architecture:** Only `tamp-syntax` changes: the parser's arithmetic
chain gets two levels and the canonical printer drops the parentheses
those levels make redundant. The AST is unchanged, so sema, IR,
interpreter and backend are untouched. The rest is documentation, the
guide, one field in `run.py`'s results, and a measurement run.

**Tech stack:** Rust (Cargo workspace, `cargo test`, clippy, rustfmt),
Python 3 for the research scripts, Ollama for the local models.

**Conventions:** commit with the existing git identity, no attribution
trailers. All commands run from the repository root unless a step says
otherwise. On Windows use Git Bash or PowerShell; the commands below are
the same in both.

---

## File map

| file | change |
|---|---|
| `crates/tamp-syntax/src/parser.rs` | `arith` split into `sum`, `term`, `bit_chain`, `reject_mixed`, `binary` |
| `crates/tamp-syntax/src/printer.rs` | `needs_parens`: no parentheses for a product inside a sum |
| `crates/tamp-syntax/src/lib.rs` | parser and printer unit tests |
| `tests/programs/run/precedence.tamp` | new golden program |
| `tests/programs/reject/mixed_ops.tamp` | a mix that is still an error |
| `tests/programs/reject/mixed_shift.tamp` | new reject program |
| `docs/decisions/0016-multiplicative-precedence.md` | new decision record |
| `docs/decisions/0003-surface-syntax.md` | status line only |
| `docs/decisions/README.md` | table row |
| `SPECIFICATION.md` | grammar and §2.1 |
| `docs/specification/diagnostics.md` | example of a grouping choice |
| `docs/architecture/overview.md` | parser paragraph |
| `README.md` | priorities line and "What is different" item |
| `CHANGELOG.md` | entries |
| `research/tokenization/README.md` | note that counts predate 0016 |
| `research/generation/guide_tamp.md` | common mistakes, new grouping paragraph |
| `research/generation/run.py` | `guide_sha256` in Tamp results |
| `research/generation/README.md` | guide size, second pilot section |
| `research/README.md` | H3 |
| `ROADMAP.md` | status line |

---

### Task 1: Parser, multiplicative before additive

**Files:**
- Modify: `crates/tamp-syntax/src/parser.rs:526-562` (the `arith` function)
- Test: `crates/tamp-syntax/src/lib.rs` (the `tests` module)

- [ ] **Step 1: Write the failing tests**

In `crates/tamp-syntax/src/lib.rs`, inside `mod tests`, add after the
`roundtrip` helper:

```rust
    /// The tail expression of `fn f()->i64{<expr>}` with every binary
    /// operation parenthesized, to show the tree the parser built.
    fn tree(expr: &str) -> String {
        fn paren(e: &Expr) -> String {
            match &e.kind {
                ExprKind::Binary { op, lhs, rhs } => {
                    format!("({}{}{})", paren(lhs), op.symbol(), paren(rhs))
                }
                _ => crate::printer::print_expr(e),
            }
        }
        let p = ok(&format!("fn f()->i64{{{expr}}}"));
        paren(p.functions[0].body.tail.as_ref().unwrap())
    }

    #[test]
    fn multiplicative_binds_tighter_than_additive() {
        for (expr, want) in [
            ("a+b*c", "(a+(b*c))"),
            ("a*b+c", "((a*b)+c)"),
            ("a-b*c", "(a-(b*c))"),
            ("a*b-c*d", "((a*b)-(c*d))"),
            ("a+b/c", "(a+(b/c))"),
            ("a-b%c", "(a-(b%c))"),
            ("a+%b*%c", "(a+%(b*%c))"),
            ("a-b-c", "((a-b)-c)"),
            ("a*b/c", "((a*b)/c)"),
            ("a+b*c*d-e", "((a+((b*c)*d))-e)"),
            ("-a*b+c[0]*d", "((-a*b)+(c[0]*d))"),
            ("(a+b)*c", "((a+b)*c)"),
        ] {
            assert_eq!(tree(expr), want, "{expr}");
        }
    }

    #[test]
    fn other_groups_still_do_not_mix() {
        for src in [
            "fn f()->i64{1&2+3}",
            "fn f()->i64{1+2&3}",
            "fn f()->i64{1*2<<3}",
            "fn f()->i64{1+2*3&4}",
            "fn f()->i64{1<<2+3}",
            "fn f()->i64{1&2|3}",
            "fn f()->i64{1^2*3}",
        ] {
            assert_eq!(err_codes(src), vec![codes::MIXED_OPERATORS], "{src}");
        }
    }

    #[test]
    fn grouping_error_names_the_chain_it_follows() {
        let msg = |src: &str| parse_source(src).1[0].message.clone();
        assert_eq!(
            msg("fn f()->i64{1+2*3&4}"),
            "`&` cannot follow a `+/-` chain without parentheses"
        );
        assert_eq!(
            msg("fn f()->i64{1*2<<3}"),
            "`<<` cannot follow a `*,/,%` chain without parentheses"
        );
        assert_eq!(
            msg("fn f()->i64{1&2+3}"),
            "`+` cannot follow a `&` chain without parentheses"
        );
    }
```

Replace the body of `rejects_ambiguous_operator_mixes` so that it no
longer expects `1+2*3` to fail:

```rust
    #[test]
    fn rejects_ambiguous_operator_mixes() {
        ok("fn f()->i64{1+2*3}");
        assert_eq!(err_codes("fn f()->i64{1&2|3}"), vec![codes::MIXED_OPERATORS]);
        assert_eq!(err_codes("fn f()->i64{1<<2+3}"), vec![codes::MIXED_OPERATORS]);
        assert_eq!(err_codes("fn f()->bool{1<2<3}"), vec![codes::CHAINED_COMPARISON]);
        assert_eq!(
            err_codes("fn f()->bool{true&&false||true}"),
            vec![codes::MIXED_LOGICAL]
        );
    }
```

Replace `grouping_suggestions_are_well_formed` with:

```rust
    #[test]
    fn grouping_suggestions_are_well_formed() {
        let suggested = |src: &str| -> Vec<String> {
            let (_, d) = parse_source(src);
            d[0].suggestions
                .iter()
                .map(|s| {
                    let mut edits = s.edits.clone();
                    edits.sort_by_key(|e| std::cmp::Reverse(e.span.start));
                    let mut out = src.to_string();
                    for e in edits {
                        out.replace_range(e.span.start as usize..e.span.end as usize, &e.text);
                    }
                    out
                })
                .collect()
        };
        for (src, want) in [
            ("fn f()->i64{1&2+3}", ["fn f()->i64{(1&2)+3}", "fn f()->i64{1&(2+3)}"]),
            ("fn f()->i64{1+2*3&4}", ["fn f()->i64{(1+2*3)&4}", "fn f()->i64{1+2*(3&4)}"]),
            ("fn f()->i64{1*2<<3}", ["fn f()->i64{(1*2)<<3}", "fn f()->i64{1*(2<<3)}"]),
        ] {
            let got = suggested(src);
            assert_eq!(got, want, "{src}");
            for s in &got {
                ok(s);
            }
        }
    }
```

- [ ] **Step 2: Run the tests and check they fail**

Run: `cargo test -p tamp-syntax`

Expected: `multiplicative_binds_tighter_than_additive` and
`rejects_ambiguous_operator_mixes` FAIL with "unexpected diagnostics for
..." (the old parser rejects `a+b*c`), and `grouping_suggestions_are_well_formed`
FAILS on `1+2*3&4` (the old parser reports the `*`, not the `&`). The
other new tests may pass already.

- [ ] **Step 3: Implement the two-level chain**

In `crates/tamp-syntax/src/parser.rs`, replace the whole `fn arith`
(from `fn arith(&mut self) -> PResult<Expr> {` to its closing brace,
just before `fn unary`) with:

```rust
    fn arith(&mut self) -> PResult<Expr> {
        let first = self.unary()?;
        let Some(op) = arith_op(self.peek()) else {
            return Ok(first);
        };
        match op.group() {
            OpGroup::Additive | OpGroup::Multiplicative => self.sum(first),
            group => self.bit_chain(first, group),
        }
    }

    /// `a+b*c-d`: multiplicative operators bind tighter than additive ones,
    /// and each level is left-associative. An operator of another group
    /// after the sum is a grouping error.
    fn sum(&mut self, first: Expr) -> PResult<Expr> {
        let (mut lhs, mut last) = self.term(first)?;
        let mut group = OpGroup::Multiplicative;
        while let Some(op) = arith_op(self.peek()).filter(|o| o.group() == OpGroup::Additive) {
            self.bump();
            let operand = self.unary()?;
            let (rhs, rhs_last) = self.term(operand)?;
            last = rhs_last;
            group = OpGroup::Additive;
            lhs = self.binary(op, lhs, rhs);
        }
        self.reject_mixed(&lhs, group, last)?;
        Ok(lhs)
    }

    /// The multiplicative chain that starts with `first`, and the span of
    /// its last operand.
    fn term(&mut self, first: Expr) -> PResult<(Expr, Span)> {
        let mut last = first.span;
        let mut lhs = first;
        while let Some(op) = arith_op(self.peek()).filter(|o| o.group() == OpGroup::Multiplicative) {
            self.bump();
            let rhs = self.unary()?;
            last = rhs.span;
            lhs = self.binary(op, lhs, rhs);
        }
        Ok((lhs, last))
    }

    /// A chain of one bit or shift group, such as `a&b&c` or `a<<b>>c`.
    /// Any other arithmetic operator after it is a grouping error.
    fn bit_chain(&mut self, first: Expr, group: OpGroup) -> PResult<Expr> {
        let mut last = first.span;
        let mut lhs = first;
        while let Some(op) = arith_op(self.peek()).filter(|o| o.group() == group) {
            self.bump();
            let rhs = self.unary()?;
            last = rhs.span;
            lhs = self.binary(op, lhs, rhs);
        }
        self.reject_mixed(&lhs, group, last)?;
        Ok(lhs)
    }

    /// Reports `TAMP-E0202` if an arithmetic operator follows `chain`, a
    /// chain of `group` whose last operand spans `last`.
    fn reject_mixed(&mut self, chain: &Expr, group: OpGroup, last: Span) -> PResult<()> {
        let Some(op) = arith_op(self.peek()) else {
            return Ok(());
        };
        self.bump();
        let rhs = self.unary()?;
        self.diags.push(grouping_error(
            codes::MIXED_OPERATORS,
            &format!(
                "`{}` cannot follow a `{}` chain without parentheses",
                op.symbol(),
                group_example(group)
            ),
            chain.span,
            last,
            rhs.span,
        ));
        Err(Fatal)
    }

    fn binary(&mut self, op: BinaryOp, lhs: Expr, rhs: Expr) -> Expr {
        let span = lhs.span.to(rhs.span);
        self.node(
            ExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            span,
        )
    }
```

`OpGroup`, `BinaryOp`, `Span` and `ExprKind` are already in scope in
`parser.rs` (the old `arith` and `grouping_error` use them). If the
compiler reports one missing, add it to the existing `use crate::ast::...`
or `use tamp_diagnostics::...` line.

- [ ] **Step 4: Run the tests and check they pass**

Run: `cargo test -p tamp-syntax`

Expected: all tests pass (the 16 existing ones and the 3 new ones). The
printer still adds parentheses around products in sums, so
`roundtrips_assorted_programs` still passes.

- [ ] **Step 5: Format, lint, commit**

```
cargo fmt --all
cargo clippy -p tamp-syntax --all-targets --locked -- -D warnings
git add crates/tamp-syntax/src/parser.rs crates/tamp-syntax/src/lib.rs
git commit -m "Parse multiplicative operators tighter than additive ones"
```

---

### Task 2: Printer, no parentheses around products in sums

**Files:**
- Modify: `crates/tamp-syntax/src/printer.rs:66-82` (`needs_parens`)
- Test: `crates/tamp-syntax/src/lib.rs`

- [ ] **Step 1: Write the failing test**

In `crates/tamp-syntax/src/lib.rs`, inside `mod tests`, add:

```rust
    #[test]
    fn canonical_form_drops_parentheses_the_levels_make_redundant() {
        for (src, want) in [
            ("fn f()->i64{1+(2*3)}", "fn f()->i64{1+2*3}\n"),
            ("fn f()->i64{(1*2)+3}", "fn f()->i64{1*2+3}\n"),
            ("fn f()->i64{1-(2*3)}", "fn f()->i64{1-2*3}\n"),
            ("fn f()->i64{(1*2)-(3*4)}", "fn f()->i64{1*2-3*4}\n"),
            ("fn f()->i64{1+%(2*%3)}", "fn f()->i64{1+%2*%3}\n"),
            ("fn f()->i64{(1+2)*3}", "fn f()->i64{(1+2)*3}\n"),
            ("fn f()->i64{1*(2+3)}", "fn f()->i64{1*(2+3)}\n"),
            ("fn f()->i64{1-(2-3)}", "fn f()->i64{1-(2-3)}\n"),
            ("fn f()->i64{1/(2*3)}", "fn f()->i64{1/(2*3)}\n"),
            ("fn f()->i64{(1+2*3)&4}", "fn f()->i64{(1+2*3)&4}\n"),
            ("fn f()->i64{1&(2*3)}", "fn f()->i64{1&(2*3)}\n"),
            ("fn f()->i64{(1<<2)+3}", "fn f()->i64{(1<<2)+3}\n"),
        ] {
            assert_eq!(roundtrip(src), want, "{src}");
        }
    }
```

- [ ] **Step 2: Run it and check it fails**

Run: `cargo test -p tamp-syntax canonical_form_drops`

Expected: FAIL on the first case: left `"fn f()->i64{1+(2*3)}\n"`, right
`"fn f()->i64{1+2*3}\n"`.

- [ ] **Step 3: Change `needs_parens`**

In `crates/tamp-syntax/src/printer.rs`, replace the `ExprKind::Binary`
arm of `needs_parens`:

```rust
        ExprKind::Binary { op, .. } => {
            let g = op.group();
            let (ct, pt) = (tier(g), tier(parent));
            if ct != pt {
                return ct < pt;
            }
            if g == OpGroup::Comparison {
                return true;
            }
            g != parent || side == Side::Right
        }
```

with:

```rust
        ExprKind::Binary { op, .. } => {
            let g = op.group();
            let (ct, pt) = (tier(g), tier(parent));
            if ct != pt {
                return ct < pt;
            }
            if g == OpGroup::Comparison {
                return true;
            }
            if g == parent {
                return side == Side::Right;
            }
            // A product inside a sum needs no parentheses on either side
            // (decision 0016); every other mix of groups does.
            !(g == OpGroup::Multiplicative && parent == OpGroup::Additive)
        }
```

- [ ] **Step 4: Run the crate's tests**

Run: `cargo test -p tamp-syntax`

Expected: all pass, including `never_panics_on_mutated_input`, which
re-parses everything it prints.

- [ ] **Step 5: Format, lint, commit**

```
cargo fmt --all
cargo clippy -p tamp-syntax --all-targets --locked -- -D warnings
git add crates/tamp-syntax/src/printer.rs crates/tamp-syntax/src/lib.rs
git commit -m "Print products inside sums without parentheses"
```

---

### Task 3: Golden and reject programs

**Files:**
- Create: `tests/programs/run/precedence.tamp`
- Modify: `tests/programs/reject/mixed_ops.tamp`
- Create: `tests/programs/reject/mixed_shift.tamp`

- [ ] **Step 1: Compute the expected output independently**

Run:

```
python -I -c "a,b,c,d,e=7,5,3,2,1; print(a+b*c, a*b+c, a-b*c, a*b-c*d, a+b//c, a-b%c, a-b-c, a*b//c, a+b*c*d-e, -a*b+c*d, (250+(10*30)%256)%256, sep='\n')"
```

Expected output, one value per line:
`22 38 -8 29 8 5 -1 11 36 -29 38`. All operands are positive except in
`-a*b`, so Python's `//` and `%` agree with Tamp's truncating division
here.

- [ ] **Step 2: Write the golden program**

Create `tests/programs/run/precedence.tamp`:

```
// Multiplicative operators bind tighter than additive ones (decision 0016).
// stdout: 22
// stdout: 38
// stdout: -8
// stdout: 29
// stdout: 8
// stdout: 5
// stdout: -1
// stdout: 11
// stdout: 36
// stdout: -29
// stdout: 38
fn main(){
  let a=7;let b=5;let c=3;let d=2;let e=1;
  print(a+b*c);
  print(a*b+c);
  print(a-b*c);
  print(a*b-c*d);
  print(a+b/c);
  print(a-b%c);
  print(a-b-c);
  print(a*b/c);
  print(a+b*c*d-e);
  print(-a*b+c*d);
  let x=u8(250);let y=u8(10);let z=u8(30);
  print(x+%y*%z);
}
```

- [ ] **Step 3: Update the reject programs**

Replace the contents of `tests/programs/reject/mixed_ops.tamp` with:

```
// error: TAMP-E0202
fn f(a:i64,b:i64)->i64{a&b+1}
```

Create `tests/programs/reject/mixed_shift.tamp`:

```
// error: TAMP-E0202
fn f(a:i64,b:i64)->i64{a*b<<2}
```

- [ ] **Step 4: Run the golden and reject tests**

Run: `cargo test -p tamp-cli --test programs --locked`

Expected: all pass. `precedence.tamp` runs in the interpreter and as a
native executable at both optimization levels.

- [ ] **Step 5: Commit**

```
git add tests/programs/run/precedence.tamp tests/programs/reject/mixed_ops.tamp tests/programs/reject/mixed_shift.tamp
git commit -m "Add golden and reject programs for the precedence levels"
```

---

### Task 4: Whole suite

- [ ] **Step 1: Run what CI runs**

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked
cargo test --workspace --locked
```

Expected: no formatting changes, no warnings, all tests pass, including
`differential` (its generator parenthesizes everything, so it is
unaffected) and the CLI tests.

- [ ] **Step 2: Fuzz briefly, if cargo-fuzz and a nightly toolchain are installed**

```
cargo +nightly fuzz run parse fuzz/corpus/parse tests/programs examples -- -dict=fuzz/tamp.dict -max_len=4096 -max_total_time=60
```

Expected: no crash. If cargo-fuzz is not installed, skip this step; CI
runs both fuzz targets for a minute on every push.

- [ ] **Step 3: Fix and commit anything the suite found**

If a step failed, fix the cause in the code from Tasks 1-3 and commit
with a message that names the failure. If everything passed, there is
nothing to commit.

---

### Task 5: Decision record and language documentation

**Files:**
- Create: `docs/decisions/0016-multiplicative-precedence.md`
- Modify: `docs/decisions/0003-surface-syntax.md:3`,
  `docs/decisions/README.md`, `SPECIFICATION.md:58` and §2.1,
  `docs/specification/diagnostics.md:51`,
  `docs/architecture/overview.md:47-50`, `README.md:6` and `README.md:30-32`,
  `CHANGELOG.md`, `research/tokenization/README.md`

- [ ] **Step 1: Write decision 0016**

Create `docs/decisions/0016-multiplicative-precedence.md`:

```markdown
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
```

- [ ] **Step 2: Mark 0003 and update the table**

In `docs/decisions/0003-surface-syntax.md`, replace line 3:

```
Status: accepted (provisional; to be revisited when more tokenizers are measured)
```

with:

```
Status: accepted (provisional; to be revisited when more tokenizers are measured). The arithmetic part of the grouping rule is superseded by [0016](0016-multiplicative-precedence.md).
```

In `docs/decisions/README.md`, change the 0003 row's status cell from
`accepted (provisional)` to `accepted (provisional); grouping partly superseded by 0016`,
and add after the 0015 row:

```
| [0016](0016-multiplicative-precedence.md) | Multiplicative operators bind tighter than additive ones | accepted |
```

- [ ] **Step 3: Update the specification**

In `SPECIFICATION.md`, replace the grammar line

```
arith     = unary ( binop unary )*      // all binops from one group, see 2.1
```

with

```
arith     = sum | bitchain              // see 2.1
sum       = term ( addop term )*
term      = unary ( mulop unary )*
bitchain  = unary ( bitop unary )+      // all bitops from one group
addop     = "+" | "-" | "+%" | "-%"
mulop     = "*" | "/" | "%" | "*%"
bitop     = "&" | "|" | "^" | "<<" | ">>"
```

In §2.1, replace the table row

```
| arithmetic | see groups | left-associative within one group |
```

with

```
| arithmetic | see groups | multiplicative binds tighter than additive; left-associative within a level |
```

and replace the paragraph that starts "Arithmetic groups: additive" and
ends "indexing binds tighter than unary operators." with:

```
Arithmetic groups: additive `+ - +% -%`, multiplicative `* / % *%`, `&`, `|`,
`^`, and shift `<< >>`. Multiplicative operators bind tighter than
additive ones, and each level is left-associative: `a+b*c` is `a+(b*c)`
and `a-b-c` is `(a-b)-c` (decision 0016). The other groups mix with no
operator outside their own group without parentheses: `a&b+c`,
`a*b<<2` and `a&b|c` are errors (`TAMP-E0202`) whose diagnostic offers
both groupings as alternative suggestions. Unary operators bind tighter
than any binary operator, and indexing binds tighter than unary
operators.
```

- [ ] **Step 4: Update the other documents**

`docs/specification/diagnostics.md` line 51: replace "choosing how to
group `a+b*c`" with "choosing how to group `a&b+c`".

`docs/architecture/overview.md`: replace "(no implicit precedence between
operator groups, non-associative comparisons)" with "(two arithmetic
levels, no implicit precedence between any other operator groups,
non-associative comparisons)".

`README.md` line 6: replace "a grammar with no\nhidden precedence" with
"a grammar with one\nprecedence rule". Replace the item

```
- **No precedence table to remember.** `a+b*c` is an error. The diagnostic
  offers `(a+b)*c` and `a+(b*c)` as alternative fixes, and the compiler
  never guesses. Comparisons do not chain, and `&&` does not mix with `||`.
```

with

```
- **One precedence rule.** `*` binds tighter than `+`, as in school.
  Nothing else has precedence: `a&b+c` is an error, and the diagnostic
  offers `(a&b)+c` and `a&(b+c)` as alternative fixes; the compiler
  never guesses. Comparisons do not chain, and `&&` does not mix with
  `||`. The rule was relaxed from "no precedence at all" after a
  generation experiment ([decision 0016](docs/decisions/0016-multiplicative-precedence.md)).
```

`CHANGELOG.md`: add at the end of the "Unreleased (0.0.0)" list:

```
- Multiplicative operators bind tighter than additive ones: `a+b*c` is
  `a+(b*c)` (decision 0016). Other operator groups still need
  parentheses to mix. `tamp fmt` drops the parentheses this makes
  redundant.
```

`research/tokenization/README.md`: add at the end of study 0's "Threats
to validity" list:

```
- The counts predate decision 0016 (2026-12-19), under which canonical
  Tamp drops the parentheses around products in sums. They were not
  remeasured, so they slightly overstate Tamp's cost on programs that
  mix `+` and `*`.
```

- [ ] **Step 5: Commit**

```
git add docs/decisions SPECIFICATION.md docs/specification/diagnostics.md docs/architecture/overview.md README.md CHANGELOG.md research/tokenization/README.md
git commit -m "Record decision 0016 and update the specification"
```

---

### Task 6: Revised guide

**Files:**
- Modify: `research/generation/guide_tamp.md`
- Modify: `research/generation/README.md` (Method, "Prompts" item)

- [ ] **Step 1: Measure the current system prompt**

Run from the repository root:

```
TIKTOKEN_CACHE_DIR=research/tokenization/.cache/tiktoken python -I -c "import sys; sys.path.insert(0,'research/generation'); import run; from tokenizers import Tokenizer; import tiktoken; s=run.system_prompt('tamp'); print(len(Tokenizer.from_file('research/tokenization/.cache/qwen3.json').encode(s, add_special_tokens=False).ids), len(tiktoken.get_encoding('o200k_base').encode(s)))"
```

(In PowerShell, set `$env:TIKTOKEN_CACHE_DIR='research/tokenization/.cache/tiktoken'`
first and drop the prefix.)

Expected: `816 785`, the figures in the generation README. This is the
whole Tamp system message, guide included.

- [ ] **Step 2: Rewrite the guide**

Replace the contents of `research/generation/guide_tamp.md` with:

````markdown
Tamp is a small compiled language. A program is a list of functions; it runs `fn main()`.

Common mistakes (Tamp looks like Rust but is not Rust):

- `let` locals cannot be assigned. A variable that changes is declared with `var`: `var i=0; i=i+1;`.
- There is no `let mut`, no `+=` or other compound assignment, no methods such as `.len()`, no `as` casts, no literal suffixes such as `1u64`, no `println!`. Write `var x=0;`, `x=x+1;`, `u64(x)`, `print(x);`.
- A name cannot be declared again while it is visible (no shadowing), and `_` cannot be declared: write `for k in 0..n`.
- Bit operators never mix with other operators without parentheses: write `(h*31)&255`, not `h*31&255`, and `(x>>4)+1`, not `x>>4+1`.

Functions: `fn name(a:i64,b:u8)->i64{...}`. The last expression of a block, without `;`, is its value. `return e;` returns early. Functions may call each other in any order and recurse.

Types: `i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool`, and fixed-size arrays `[T;N]` of those scalar types (no nested arrays). There are no strings, structs, references, slices, vectors or heap.

Variables: `let x=5;` is immutable, `var y:u64=0;` is mutable. Integer literals with no other type from context are `i64`; float literals are `f64`.

No implicit conversions, not even widening. Convert with the type name: `i64(x)`, `u64(x)`, `f64(n)`, `i32(f)`. Converting a value that does not fit stops the program.

Operators: `+ - * / %` (checked: overflow stops the program), `+% -% *%` (wrapping), `& | ^ << >>`, comparisons `== != < <= > >=`, logical `&& || !`. Both operands must have the same type.

Grouping: `* / % *%` bind tighter than `+ - +% -%`, and each level chains left to right: `a+b*c` is `a+(b*c)`, `a-b-c` is `(a-b)-c`. That is the only precedence. `&`, `|`, `^` and the shifts `<< >>` each form a group that does not mix with any other operator without parentheses: `(a&b)|c`, `(a<<2)+1`. Comparisons do not chain: `a<b<c` is an error. `&&` and `||` cannot be mixed without parentheses. Unary `-` and `!` and indexing bind tightest.

Control flow: `if c {..} else if d {..} else {..}` (also an expression: `let m=if a>b {a} else {b};`), `while c {..}`, `for i in 0..n {..}` (`n` excluded; `i` has the type of the bounds), `break;`, `continue;`. No parentheses are needed around conditions.

Arrays: `var a=[0;100];` (100 zeros), `let b=[3,1,2];`, `a[i]=a[i]+1;`, indices of any integer type, checked. Arrays are values: assigning copies. Functions may take arrays as parameters (read-only) but cannot return them. At most 65,536 bytes per array. The length is the `N` of the type; there is no `.len()`.

Output: `print(e);` prints one integer, float or bool and a newline. To print several values, call `print` several times.

Comments: `// ...` to the end of the line.

Example:

```tamp
// Sum of the even squares below 1000, and the count of terms.
fn square(n:i64)->i64{n*n}
fn main(){
  var sum=0;
  var count=0;
  var i=0;
  while square(i)<1000{
    if square(i)%2==0{sum=sum+square(i);count=count+1;}
    i=i+1;
  }
  print(sum);
  print(count);
}
```
````

- [ ] **Step 3: Check that every code fragment in the guide is valid Tamp**

Create a scratch file outside the repository (for example in your temp
directory) named `guide_check.tamp`:

```
fn f(h:u64,x:u64,a:i64,b:i64,c:i64,n:i64)->i64{
  var i=0; i=i+1;
  var s=0; s=s+1;
  let p=(h*31)&255; let q=(x>>4)+1;
  let r=a+b*c; let t=a-b-c;
  let u=(a&b)|c; let v=(a<<2)+1;
  for k in 0..n{i=i+k;}
  r+t+u+v+i64(p)+i64(q)+s+i
}
fn main(){print(f(u64(3),u64(255),1,2,3,4));}
```

Run: `cargo run --release -q -p tamp-cli -- check <path to guide_check.tamp>`

Expected: no diagnostics. Then copy the guide's example program into a
second scratch file and run
`cargo run --release -q -p tamp-cli -- run <path>` on it. Expected
output: `4960` then `16` (the even squares below 1000 are 0, 4, 16, ...,
900; check with
`python -I -c "s=[i*i for i in range(32) if i*i<1000 and i*i%2==0]; print(sum(s), len(s))"`).
Delete the scratch files.

- [ ] **Step 4: Measure the new system prompt**

Rerun the command from Step 1. Record the two numbers; call them
`<qwen3>` and `<o200k>`.

- [ ] **Step 5: Update the README's prompt description**

In `research/generation/README.md`, in the Method section's
"**Prompts.**" item, the sentence ends "...816 tokens on the Qwen3
tokenizer (785 on `o200k_base`), against 13 for the other languages."
Append after it: "The revised guide of 2026-12-19 (decision 0016, with a
section of common mistakes) is <qwen3> tokens (<o200k> on `o200k_base`)."
with the numbers from Step 4.

- [ ] **Step 6: Commit**

```
git add research/generation/guide_tamp.md research/generation/README.md
git commit -m "Revise the model guide: common mistakes and the new grouping rule"
```

---

### Task 7: Record the guide's hash in results

**Files:**
- Modify: `research/generation/run.py` (imports; `main`)

- [ ] **Step 1: Add the hash**

In `research/generation/run.py`, add `import hashlib` to the imports
(alphabetical order, after `import argparse`). Add after
`def system_prompt(...)`:

```python
def guide_sha256():
    """SHA-256 of the Tamp guide, recorded with every Tamp attempt."""
    with open(os.path.join(HERE, "guide_tamp.md"), "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()
```

In `main`, just before `langs = args.langs.split(",")`, add:

```python
    guide_hash = guide_sha256()
```

and right after the two lines that build `rec`
(`rec = {"model": model, ... "context": args.context}`), add:

```python
                        if lang == "tamp":
                            rec["guide_sha256"] = guide_hash
```

- [ ] **Step 2: Check it on one attempt**

Requires Ollama running with `qwen2.5:7b`. Build the compiler first:
`cargo build --release --locked`. Then run:

```
python -I research/generation/run.py --model qwen2.5:7b --context 4096 --max-tokens 2048 --langs tamp --tasks sum_squares --out results/scratch-guide-hash.jsonl
python -I -c "import json; r=json.loads(open('research/generation/results/scratch-guide-hash.jsonl').readline()); print(r['guide_sha256'], r['outcome'])"
```

Expected: a 64-character hex string and an outcome. Delete
`research/generation/results/scratch-guide-hash.jsonl`.

- [ ] **Step 3: Commit**

```
git add research/generation/run.py
git commit -m "Record the guide's SHA-256 with every Tamp attempt"
```

---

### Task 8: Rerun the pilot

Long-running: about 23 minutes, one hour and 2.7 hours. Run each command
in the background and wait for it; `run.py` resumes a file it has
already started, so an interrupted run can be restarted with the same
command.

**Files:**
- Create: `research/generation/results/<YYYY-MM-DD of the run>-pilot-guide2.jsonl`
  (below written `<run>.jsonl`)
- Modify: `research/generation/README.md`, `research/README.md`,
  `ROADMAP.md`, `CHANGELOG.md`

- [ ] **Step 1: Build and check the models are present**

```
cargo build --release --locked
ollama list
```

Expected: `qwen2.5:7b`, `qwen3-4b-ctx20k` and `gemma4-26b-a4b-ctx8k` are
listed. If a `-ctx` variant is missing, recreate it from a Modelfile as
the generation README describes (`FROM qwen3:4b` or `FROM <GGUF path>`,
then `PARAMETER num_ctx 20480` or `8192`).

- [ ] **Step 2: Run the three models**

The same settings as the first pilot:

```
python -I research/generation/run.py --model qwen2.5:7b --context 4096 --max-tokens 2048 --samples 3 --out results/<run>.jsonl
python -I research/generation/run.py --model gemma4-26b-a4b-ctx8k --context 8192 --max-tokens 4096 --reasoning-effort none --out results/<run>.jsonl
python -I research/generation/run.py --model qwen3-4b-ctx20k --context 20480 --max-tokens 16384 --out results/<run>.jsonl
```

Expected: 234 + 78 + 78 lines in `<run>.jsonl`, and every Tamp line has
`guide_sha256`. Rust and Python are rerun too, so the comparison uses
the same day, server and settings for every language.

- [ ] **Step 3: Summarize**

```
python -I research/generation/summarize.py results/<run>.jsonl
python -I research/generation/grouping_repair.py results/<run>.jsonl
```

Expected: the correct-share table, the outcomes table and the Tamp
error-code table, as in the first pilot. `grouping_repair.py` should
find few or no `TAMP-E0202` attempts.

- [ ] **Step 4: Write the README section**

In `research/generation/README.md`, add before "## Threats to validity"
a section `## Pilot 2: decision 0016 and the revised guide (<run date>)`
containing, in this order:

1. One paragraph: what changed (decision 0016 and the revised guide, its
   token count from Task 6), what did not (models, tasks, prompts apart
   from the guide, seeds, settings), and that the two changes are
   measured together.
2. The correct-share table for both runs side by side, with columns
   `model | Tamp, pilot 1 | Tamp, pilot 2 | Rust, pilot 1 | Rust, pilot 2 | Python, pilot 1 | Python, pilot 2`,
   copied from the two `summarize.py` outputs.
3. The Tamp error-code table of pilot 2, in the same layout as pilot 1's.
4. A list of what changed in the Tamp errors: how many `TAMP-E0202`
   remain and which groups they mix; whether `TAMP-E0405` (`let`
   assignment) and the Rust-habit syntax errors went down.
5. A conclusion of two or three sentences that states how much of the
   gap to Rust closed for each model, and that differences of one or two
   programs per cell (26 attempts) are within noise for the two models
   sampled once.

- [ ] **Step 5: Update H3, the roadmap and the changelog**

`research/README.md`, H3: keep the existing italic text and append one
sentence with pilot 2's figures, e.g. "*After decision 0016 and a
revised guide (pilot 2), Tamp is correct <a>%, <b>% and <c>% against
<x>%, <y>% and <z>% for Rust.*", with the numbers from Step 3.

`ROADMAP.md`: in the generation-accuracy item, after the repair
sentence, add "Pilot 2 (decision 0016 and a revised guide): Tamp <a>%,
<b>% and <c>%, Rust <x>%, <y>% and <z>%." with the same numbers.

`CHANGELOG.md`: add "- Generation pilot 2, after decision 0016 and a
revised guide: Tamp correct <a>%, <b>% and <c>% on the three local
models, against <x>%, <y>% and <z>% for Rust."

- [ ] **Step 6: Commit**

```
git add research/generation/results/<run>.jsonl research/generation/README.md research/README.md ROADMAP.md CHANGELOG.md
git commit -m "Rerun the generation pilot after decision 0016 and the revised guide"
```

Write a commit body with the headline figures, as the earlier pilot
commits do.
