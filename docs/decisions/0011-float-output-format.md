# 0011: Float output format

Status: accepted (2026-12-13)

## Context

`print` rejected floats until an output format was specified that both
engines produce byte for byte. Two properties matter for consumers that
read program output, including models and test harnesses: the text must
identify the value exactly, and it must be the same on every platform and
in both engines. Fixed-precision formats (`%g`, `%.17g`) fail the first or
print noise digits; C library formatting differs between platforms and
cannot be called from generated code portably (it is variadic).

## Decision

`print` of an `f32` or `f64` writes (SPECIFICATION.md §5.6):

- the shortest decimal digits that read back to the same value at the
  value's own type; of equally short candidates, the closest to the exact
  value; of two equally close, the one of larger magnitude;
- positional notation when the decimal exponent `E` of the first digit is
  in `-4..=15` (`0.0001`, `100.0`), otherwise `d.ddde<E>` (`1.0e16`,
  `5.0e-324`), always with a digit on each side of the point, so every
  finite result is a valid Tamp float literal after an optional `-`;
- `-` for a negative sign bit, including `-0.0`; `inf`, `-inf`; `nan` for
  every NaN regardless of its sign bit, because hardware differs in the
  sign of generated NaNs (x86 sets it, arm64 does not).

The interpreter takes the digits from Rust's `{:e}` formatting. Native code
computes them with Ryu (Adams, PLDI 2018) written in Cranelift IR in the
generated runtime, with 128-bit tables built at compile time.

## Alternatives

- **Ties to even** (as Ryu and Python do). Rust's shortest formatting
  takes the larger candidate on an exact tie. Keeping Rust's behaviour
  lets the interpreter use the standard library's well-tested formatter
  as an independent oracle; the difference shows only on exact ties
  (`2^-25` prints `2.9802322387695313e-8`, Python gives `…312e-08`).
  Tests pin a tie case, so a change in Rust's behaviour would be caught.
- **Exponent threshold**: JavaScript switches to scientific notation at
  `1e21` and `1e-7`. Python's `-4..=15` keeps positional output within
  the 17 significant digits an `f64` can need.
- **Calling the C library** (`snprintf`, `strtod` in a shortest-search
  loop): not portable from Cranelift (variadic calls) and only as correct
  as each platform's C library.

## Consequences

- The native runtime grows by the float printer and its tables: 668
  entries of 16 bytes (10,688 bytes). They are included only in
  executables that print a float (13,824 bytes smaller otherwise on
  Windows x64, measured on benchmark 0's `fib`).
- Verification: a Rust model of exactly the generated algorithm is
  compared with Rust's formatter on every positive finite `f32`, on 2
  million random `f64` bit patterns, on every power of two and every power
  of ten with its neighbours, and on 300,000 short decimals; native output
  is compared with the interpreter by golden tests and by a float
  differential test.
