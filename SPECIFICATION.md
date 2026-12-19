# Tamp language specification, draft 0

Status: **draft 0, unstable.** This document describes the language the
compiler in this repository implements at version 0.0.0. Anything may change
before 0.1.0. Where this document and the implementation disagree, that is a
bug in one of them; please report it.

Normative words: *must*, *error* (rejected at compile time with a
diagnostic), *trap* (defined run-time failure, see §6.3).

## 1. Source text

- A source file is UTF-8 and at most 8 MiB (`TAMP-E0001`, `TAMP-E0002`).
- Outside comments, only ASCII is allowed (`TAMP-E0102`); other characters
  that start no token are `TAMP-E0101`.
- A comment starts with `//` and runs to the end of the line. Comments may
  contain any UTF-8.
- Whitespace (space, tab, CR, LF) separates tokens and is otherwise
  insignificant. There is no automatic semicolon insertion.
- A file holds at most 1,000,000 tokens (`TAMP-E0208`); expressions and
  blocks nest at most 128 deep (`TAMP-E0205`).

### 1.1 Tokens

```
ident    = [A-Za-z_][A-Za-z0-9_]*          (not a keyword)
int      = "0" | [1-9][0-9]* | "0x" [0-9a-fA-F]+
float    = [0-9]+ "." [0-9]+ ( [eE] [+-]? [0-9]+ )?
keywords = fn let var if else while for in return break continue true false
punct    = ( ) { } [ ] , ; : = -> ..
ops      = + - * / % +% -% *% & | ^ << >> ! == != < <= > >= && ||
```

Decimal literals other than `0` must not have leading zeros (`TAMP-E0104`).
Literals take no suffixes: `5u8` is an error (`TAMP-E0103`); write `u8(5)`. A
float needs digits on both sides of the point, so `0..n` lexes as a range.
Integer literal values above 2^64−1 are an error (`TAMP-E0105`).

## 2. Grammar

```
program   = function*
function  = "fn" ident "(" params? ")" ( "->" type )? block
params    = param ( "," param )*
param     = ident ":" type
type      = ident | "[" type ";" int "]"

block     = "{" stmt* expr? "}"
stmt      = ( "let" | "var" ) ident ( ":" type )? "=" expr ";"
          | place "=" expr ";"
          | expr ";"
          | blocklike                   // no ";" needed
place     = ident | postfix "[" expr "]"

expr      = logical
logical   = compare ( "&&" compare )*  |  compare ( "||" compare )*
compare   = arith ( cmpop arith )?
arith     = sum | bitchain              // see 2.1
sum       = term ( addop term )*
term      = unary ( mulop unary )*
bitchain  = unary ( bitop unary )+      // all bitops from one group
addop     = "+" | "-" | "+%" | "-%"
mulop     = "*" | "/" | "%" | "*%"
bitop     = "&" | "|" | "^" | "<<" | ">>"
unary     = ( "-" | "!" ) unary | postfix
postfix   = primary ( "[" expr "]" )*
primary   = int | float | "true" | "false"
          | ident | ident "(" ( expr ( "," expr )* )? ")"
          | "(" expr ")"
          | "[" expr ( "," expr )* "]" | "[" expr ";" int "]"
          | blocklike
          | "return" expr? | "break" | "continue"
blocklike = block
          | "if" expr block ( "else" ( block | if ) )?
          | "while" expr block
          | "for" ident "in" arith ".." arith block
```

A statement that starts with a block-like expression ends at the end of that
expression: `if c {a} else {b} - 1` is the `if` statement followed by the
expression `-1`. To use a block-like expression as an operand, put it in
parentheses or in a `let`.

### 2.1 Operators and grouping

There are three tiers, from loosest to tightest:

| tier | operators | rule |
|---|---|---|
| logical | `&&`, `\|\|` | `&&` and `\|\|` cannot be mixed without parentheses (`TAMP-E0204`) |
| comparison | `== != < <= > >=` | non-associative: `a<b<c` is an error (`TAMP-E0203`) |
| arithmetic | see groups | multiplicative binds tighter than additive; left-associative within a level |

Arithmetic groups: additive `+ - +% -%`, multiplicative `* / % *%`, `&`, `|`,
`^`, and shift `<< >>`. Multiplicative operators bind tighter than
additive ones, and each level is left-associative: `a+b*c` is `a+(b*c)`
and `a-b-c` is `(a-b)-c` (decision 0016). The other groups mix with no
operator outside their own group without parentheses: `a&b+c`,
`a*b<<2` and `a&b|c` are errors (`TAMP-E0202`) whose diagnostic offers
both groupings as alternative suggestions. Unary operators bind tighter
than any binary operator, and indexing binds tighter than unary
operators.

### 2.2 Canonical form

`tamp fmt` prints the canonical form: no optional whitespace, one function
per line, the minimum parentheses needed to preserve the tree. Printing is
a fixpoint: formatting canonical source returns it unchanged. `--pretty`
prints an indented layout that parses to the same tree. Comments are not yet
preserved by the formatter, and `tamp fmt` refuses to drop them unless
`--drop-comments` is given.

## 3. Types

| type | values |
|---|---|
| `i8 i16 i32 i64` | two's-complement integers of that width |
| `u8 u16 u32 u64` | unsigned integers of that width |
| `f32 f64` | IEEE 754 binary32 / binary64 |
| `bool` | `true`, `false` |
| `[T; N]` | `N` values of scalar type `T`, 1 ≤ N, at most 65,536 bytes |
| `()` | the unit type: the type of statements and of blocks without a value |
| never | the type of `return`, `break`, `continue`; converts to any type |

Arrays hold scalars only: no nested arrays (`TAMP-E0409`). Arrays cannot be
returned from functions (`TAMP-E0410`). There are no references, pointers,
strings, structs, generics or heap allocation in this version.

There are **no implicit conversions**, not even widening ones: an `i32` value
cannot be used where an `i64` is expected (`TAMP-E0401`). Conversions are
written `T(e)`, §5.4.

## 4. Names and scopes

- Functions and local variables share one namespace. A name may not be
  declared twice where both are in scope: no shadowing of functions,
  parameters or enclosing locals (`TAMP-E0303`). Sibling blocks may reuse a
  name.
- Function order does not matter; functions may be mutually recursive.
  Functions are not values.
- Type names, `print` and `_` are reserved and cannot name a function or
  variable (`TAMP-E0304`).
- `let` declares an immutable local; `var` a mutable one. Parameters are
  immutable. Only `var` locals and elements of `var` arrays can be assigned
  (`TAMP-E0405`, which suggests `var`).

## 5. Static semantics

### 5.1 Literal typing

A *context-typed* expression is built only from numeric literals, unary `-`
and `!`, arithmetic and bitwise operators, and blocks or `if`/`else`
expressions whose values are context-typed. It has no type of its own: it
takes the type expected by its context, which is one of:

- a `let`/`var` annotation, a parameter type, a function's return type, an
  array element type, an assignment target;
- the other operand of a binary operator or comparison, or the other branch
  of an `if`, when that one is not context-typed;
- `T(...)` with a literal argument (a *typed literal*, §5.4).

With no context, integer literals are `i64` and float literals `f64`. A
literal that does not fit its type is an error (`TAMP-E0402`), including
float literals that are infinite after rounding; float literals are rounded
to the nearest value of their type, ties to even.

### 5.2 Operators

| operators | operand types | result |
|---|---|---|
| `+ - * /` | both the same numeric type | that type |
| `%` | both the same integer type | that type (no float remainder in this version) |
| `+% -% *%` | both the same integer type | that type |
| `& \| ^` | both the same integer type | that type |
| `<< >>` | both the same integer type | that type |
| unary `-` | signed integer or float | same |
| unary `!` | integer (bitwise not) or `bool` (logical not) | same |
| `== !=` | both the same scalar type | `bool` |
| `< <= > >=` | both the same numeric type | `bool` |
| `&& \|\|` | `bool` | `bool` |

Arrays cannot be compared (`TAMP-E0404`).

### 5.3 Statements and blocks

- The value of a block is its final expression without `;`; a block without
  one has type `()`, or never if it always diverges.
- An expression statement must have type `()` or never. Discarding a value
  is an error (`TAMP-E0406`), except a function call's result, which may be
  discarded.
- `if` without `else` must have type `()`. With `else`, both branches have
  the same type, or one is never.
- `while c {..}` and `for x in a..b {..}` have type `()`; their bodies must
  have type `()`. `break` and `continue` must appear inside a loop
  (`TAMP-E0309`).
- The range of a `for` loop has two operands of the same integer type `T`;
  the loop variable is an immutable `T`.
- A function with a return type must produce a value of that type on every
  path, as its body's value or through `return`.

### 5.4 Conversions

`T(e)` converts `e` to scalar type `T`:

| from → to | behaviour |
|---|---|
| integer → integer | value preserved; **traps** if it does not fit |
| float → integer | truncates toward zero; **traps** on NaN or if the truncated value does not fit |
| integer → float | rounds to nearest, ties to even |
| `f64` → `f32` | rounds to nearest, ties to even (may give ±infinity) |
| `f32` → `f64` | exact |
| `T` → `T` | identity |

`bool` converts to and from nothing (`TAMP-E0407`). When `e` is a literal,
`T(e)` is a typed literal checked at compile time instead: `u8(300)` is an
error, not a trap.

### 5.5 Program entry

A program to be built or run must define `fn main()` or `fn main()->i32`
(`TAMP-E0501`, `TAMP-E0502`). `tamp check` does not require `main`.

### 5.6 `print`

`print(e)` takes one integer, float or `bool` argument and writes its text
followed by `\n` to standard output. Arrays and `()` cannot be printed
(`TAMP-E0411`).

- Integers: decimal, with `-` for negative values.
- `bool`: `true` or `false`.
- Floats (`f32`, `f64`), see docs/decisions/0011-float-output-format.md:
  - NaN prints `nan` whatever its sign bit; infinities print `inf` and
    `-inf`. Otherwise the text starts with `-` if the sign bit is set
    (`-0.0` included).
  - The digits are the shortest decimal digit string that reads back as
    the same value at the value's own type (an `f32` gets `f32` digits:
    `f32(0.1)` prints `0.1`). Among equally short candidates the closest to
    the exact value is used, and of two equally close, the one of larger
    magnitude.
  - Let `E` be the decimal exponent of the first digit. If `-4 <= E <= 15`
    the value is written positionally, with at least one digit on each side
    of the point: `0.0001`, `2.5`, `100.0`, `1000000000000000.0`. Otherwise
    it is written as the first digit, `.`, the remaining digits (or `0`),
    `e`, and `E` in decimal with `-` if negative: `1.0e16`, `1.5e-5`,
    `5.0e-324`.

  Every finite float prints as a valid float literal (after the optional
  `-`) that denotes the same value.

## 6. Dynamic semantics

### 6.1 Evaluation order

Evaluation is strict and left-to-right: operands of a binary operator left
then right; call arguments in order; array literal elements in order; for
`a[i] = e`, the index `i` before `e`; for `for x in a..b`, `a` then `b`, once,
before the first iteration. `&&` and `||` short-circuit. A trap stops
evaluation immediately; effects that happened before it (such as output) are
kept.

### 6.2 Integer arithmetic

`+ - *` and unary `-` are **checked**: if the mathematical result does not fit
the type, the program traps with `integer_overflow`. `+% -% *%` wrap modulo
2^bits. `/` truncates toward zero; `%` gives the remainder with the sign of
the dividend, so `a == (a/b)*b + a%b`. Division or remainder by zero traps
with `division_by_zero`; `MIN / -1` and `MIN % -1` trap with
`integer_overflow`.

`a << n` and `a >> n` trap with `shift_out_of_range` unless `0 <= n < bits`.
`<<` discards bits shifted out (it never traps for overflow); `>>` is an
arithmetic shift for signed types and a logical shift for unsigned types.

### 6.3 Traps

A trap ends the program: the message `tamp: trap: <kind>` and a newline are
written to standard error, and the process exits with status **101**.

| kind | cause |
|---|---|
| `integer_overflow` | checked arithmetic or negation overflow; `MIN/-1`, `MIN%-1` |
| `division_by_zero` | `/` or `%` by zero |
| `shift_out_of_range` | shift amount negative or ≥ bit width |
| `conversion_out_of_range` | `T(e)` value does not fit, or is NaN |
| `index_out_of_bounds` | index negative or ≥ array length |
| `stack_overflow` | a call would exceed the native stack budget (§6.7; native code only) |

### 6.4 Floating point

`+ - * /` and unary `-` on floats follow IEEE 754 with round-to-nearest-even
and never trap; they can produce infinities and NaN. Comparisons follow IEEE
754: every comparison with NaN is false except `!=`, which is true.

### 6.5 Arrays

Arrays have value semantics: `let b = a` copies, and assigning an array copies
it, including `a = [a[1], a[0]]`, whose right side is evaluated fully before
`a` changes. Passing an array to a function cannot be observed to copy,
because parameters are immutable. Every element access is bounds-checked.

### 6.6 Program execution

The program runs `main`. If `main` returns an `i32`, that is the exit status
of the process; otherwise the status is 0. On POSIX systems only the low 8
bits of the status are visible to the parent; `tamp run` and `tamp interp`
report the low 8 bits on every platform.

Output written with `print` reaches standard output in program order; it is
not reordered with respect to the trap message on standard error.

### 6.7 Resource limits

**Native stack.** A native program has a stack budget of 4 MiB, measured
from the stack pointer at process entry. Before every call, including the
call to `main`, the caller checks that the callee's frame fits in what is
left of the budget, using a conservative estimate of the frame size (its
arrays, 16 bytes per scalar local and temporary, and 4 KiB). If it does
not, the program traps with `stack_overflow`. Calls in the same
straight-line stretch of code (no branch between them) are checked
together, before the first of them, for the largest of their frames, so
the trap can come before effects between those calls. How deep a
recursion can go therefore depends on frame sizes and the optimization
level, which also decides whether small functions are inlined and whether
a function's call to itself as its last action reuses its frame (then the
recursion needs no stack at all). Running out of stack is always this
trap, never a crash: for example, a recursive function with one integer
parameter reaches a depth of about 65,000 with optimizations and 87,000
without (measured on x86-64 Windows).

The budget relies on the real stack being larger, which holds for the
default 8 MiB main-thread stacks of Linux and macOS and for Windows
executables, which are linked with an 8 MiB stack. If the operating system
gives the process less than about 5 MiB of stack (for example `ulimit -s`
set lower), deep recursion can still end in a crash. Stack probes are
emitted for every frame, so a frame never skips over the guard page.

**Interpreter.** `tamp interp` instead enforces an instruction budget, a
call-depth limit and a memory budget, and reports `TAMP-E0801`,
`TAMP-E0802` or `TAMP-E0803` (exit 4). The two engines therefore stop deep
recursion at different points, in different ways; programs that stay
within both limits behave identically.

## 7. What is not specified yet

Modules, imports, strings, structs, references, heap memory, a
foreign-function interface and concurrency. See ROADMAP.md.
