# Experiment: a fast path for checked 64-bit multiplication (not adopted)

## Question

Benchmark 0 measured a 39% cost for overflow checks in `sumsq`, an `i64`
multiply-add loop. Where does it come from, and can a different lowering
of the checks remove it?

## Decomposition

The four programs here are `sumsq` with every check (`checked.tamp`), with
only the multiply wrapping (`mul_wrapping.tamp`), with only the two adds
wrapping (`add_wrapping.tamp`), and with nothing checked
(`wrapping.tamp`). Baseline compiler: commit `db4016e`. Machine: AMD Ryzen
5 3600, Windows 11. Nine interleaved runs after a warm-up;
[results-baseline.csv](results-baseline.csv).

| variant | median s (min-max) | vs wrapping |
|---|---|---|
| checked | 0.297 (0.295-0.300) | +39% |
| mul_wrapping (adds checked) | 0.245 (0.244-0.253) | +14% |
| add_wrapping (multiply checked) | 0.255 (0.253-0.271) | +19% |
| wrapping | 0.214 (0.212-0.217) | |

The disassembly (x86-64, `dumpbin /disasm` of the object file) shows:

- the add checks are `add` followed by `jo`, the same instructions LLVM
  uses for Rust's checked adds;
- the checked multiply is `mov rax, rsi; imul rsi; jo`: Cranelift lowers
  `smul_overflow` to the one-operand `imul`, which produces a 128-bit
  result in `rdx:rax`, where the two-operand `imul` would set the same
  overflow flag.

## Change tried

[fast-path.diff](fast-path.diff): when both operands fit in 32 bits, the
64-bit product cannot overflow, so multiply with a plain `imul`; otherwise
branch to an out-of-line block with the overflow-checked multiply. The
second version of the patch (the one saved here) keeps the fast path as
the fall-through and tests `((x + 2^31) | (y + 2^31)) >> 32` against zero.
Same machine, same session; [results-fast-path.csv](results-fast-path.csv).

| variant | baseline | fast path |
|---|---|---|
| checked | 0.297 | 0.298 |
| mul_wrapping | 0.245 | 0.245 |
| add_wrapping | 0.255 | **0.276** |
| wrapping | 0.214 | 0.213 |

## Result

No gain where it was meant to help, and the multiply-only case is 8%
slower. The one-operand `imul` is therefore not what makes the check
expensive here; the range test and the extra branch cost more than it
does. The change was not adopted.

What remains open: the checks add only a few instructions, yet cost 39%
together, and Rust's checked build of the same kernel (0.193 s in benchmark
0) is faster than Tamp's build with no checks at all. Further gains are
more likely from removing checks that cannot fail (for example `i = i + 1`
inside `while i < 200000000`, which needs range analysis on the IR) or
from general code quality than from a different instruction sequence for
the same checks. That is a hypothesis, not a measurement.

## Reproduce

```
cargo build --release
python -I research/benchmarks/experiments/mul64-fast-path/run.py baseline
git apply research/benchmarks/experiments/mul64-fast-path/fast-path.diff
cargo build --release
python -I research/benchmarks/experiments/mul64-fast-path/run.py fast-path
git checkout crates/tamp-codegen/src/emit.rs
```
