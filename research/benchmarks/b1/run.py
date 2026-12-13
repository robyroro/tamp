"""Benchmark 1: a broader set of programs, Tamp against Rust.

For each program in programs/, three executables are built:

  tamp            programs/<p>.tamp  tamp build (default optimization)
  rust_unchecked  programs/<p>.rs    rustc -C opt-level=3 -C overflow-checks=off
  rust_checked    programs/<p>.rs    rustc -C opt-level=3 -C overflow-checks=on

All three must print the same output, or the run is aborted. Each is run
once to warm up, then --runs times, interleaved round-robin. Wall-clock
time of the whole process is measured with time.perf_counter.

It also counts, in the IR from `tamp emit-ir`, the places where Tamp
programs check for integer overflow (`+ - *`), array bounds and integer
conversions, and how many of them range analysis proved unnecessary.
These are static counts (places in the code), not counts of checks
executed.

Usage (from the repository root, after `cargo build --release`):

    python -I research/benchmarks/b1/run.py [--runs N] [--programs a,b,...]

Writes research/benchmarks/b1/results/<date>-<host-os>-<commit>.csv (every
run) and .md (summary with machine details and check counts).
"""

import argparse
import csv
import importlib.util
import os
import platform
import re
import statistics
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
PROGRAMS = os.path.join(HERE, "programs")
EXE = ".exe" if os.name == "nt" else ""
VARIANTS = ["tamp", "rust_unchecked", "rust_checked"]

# Environment and timing helpers are shared with benchmark 0.
_spec = importlib.util.spec_from_file_location("bench0", os.path.join(HERE, "..", "run.py"))
bench0 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bench0)

INT_RANGE = {}
for _bits in (8, 16, 32, 64):
    INT_RANGE[f"i{_bits}"] = (-(1 << (_bits - 1)), (1 << (_bits - 1)) - 1)
    INT_RANGE[f"u{_bits}"] = (0, (1 << _bits) - 1)


def check_counts(ir):
    """(proven, total) check sites per kind in printed IR."""
    counts = {"overflow": [0, 0], "bounds": [0, 0], "conversion": [0, 0]}
    for m in re.finditer(r"= (add|sub|mul)(\.proven)?\.([iu]\d+) ", ir):
        counts["overflow"][0] += bool(m.group(2))
        counts["overflow"][1] += 1
    for m in re.finditer(r"(load|store)\.elem(\.proven)? ", ir):
        counts["bounds"][0] += bool(m.group(2))
        counts["bounds"][1] += 1
    for m in re.finditer(r"convert(\.proven)?\.([iu]\d+)\.([iu]\d+) ", ir):
        src, dst = INT_RANGE[m.group(2)], INT_RANGE[m.group(3)]
        if src[0] >= dst[0] and src[1] <= dst[1]:
            continue  # widening: never checked
        counts["conversion"][0] += bool(m.group(1))
        counts["conversion"][1] += 1
    return counts


def build(program, tamp, out):
    exes = {"tamp": os.path.join(out, f"{program}-tamp{EXE}")}
    bench0.run([tamp, "build", os.path.join(PROGRAMS, f"{program}.tamp"), "-o", exes["tamp"]])
    for variant, checks in [("rust_unchecked", "off"), ("rust_checked", "on")]:
        exe = os.path.join(out, f"{program}-{variant}{EXE}")
        bench0.run(["rustc", "--edition", "2021", "-C", "opt-level=3", "-C", f"overflow-checks={checks}",
                    "-C", "debuginfo=0", "-o", exe, os.path.join(PROGRAMS, f"{program}.rs")], cwd=out)
        exes[variant] = exe
    return exes


def main():
    names = sorted(f[:-5] for f in os.listdir(PROGRAMS) if f.endswith(".tamp"))
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=7)
    ap.add_argument("--programs", default=",".join(names))
    ap.add_argument("--tamp", default=os.path.join(ROOT, "target", "release", f"tamp{EXE}"))
    args = ap.parse_args()

    env = bench0.environment(args.tamp)
    programs = args.programs.split(",")
    rows, checks = [], {}
    with tempfile.TemporaryDirectory() as out:
        for program in programs:
            ir = bench0.run([args.tamp, "emit-ir", os.path.join(PROGRAMS, f"{program}.tamp")]).stdout
            checks[program] = check_counts(ir)
            exes = build(program, args.tamp, out)
            outputs = {v: bench0.time_once(exes[v])[1] for v in VARIANTS}  # warm-up and output check
            if len(set(outputs.values())) != 1:
                raise SystemExit(f"{program}: variants disagree: {outputs}")
            for i in range(args.runs):
                for v in VARIANTS:
                    t, _ = bench0.time_once(exes[v])
                    rows.append((program, v, i, t))
                    print(f"{program:10} {v:15} run {i}: {t:.3f}s", flush=True)

    os.makedirs(os.path.join(HERE, "results"), exist_ok=True)
    stem = os.path.join(HERE, "results", f"{env['date']}-{platform.system().lower()}-{env.pop('commit_id')}")
    with open(stem + ".csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["program", "variant", "run", "seconds"])
        for r in rows:
            w.writerow([r[0], r[1], r[2], f"{r[3]:.6f}"])

    lines = [f"# Benchmark 1, {env['date']}", ""]
    lines += [f"- {k}: {v}" for k, v in env.items() if k != "date"]
    lines += [f"- runs per variant: {args.runs} (after one warm-up run), interleaved", ""]
    lines += ["Median wall time in seconds (min-max), and medians relative to `rust_unchecked`.", ""]
    lines += ["| program | " + " | ".join(VARIANTS) + " | tamp / rust_unchecked | rust_checked / rust_unchecked |",
              "|---|" + "---|" * (len(VARIANTS) + 2)]
    for program in programs:
        cells, med = [], {}
        for v in VARIANTS:
            ts = [r[3] for r in rows if r[0] == program and r[1] == v]
            med[v] = statistics.median(ts)
            cells.append(f"{med[v]:.3f} ({min(ts):.3f}-{max(ts):.3f})")
        lines.append(f"| {program} | " + " | ".join(cells)
                     + f" | {med['tamp'] / med['rust_unchecked']:.2f}"
                     + f" | {med['rust_checked'] / med['rust_unchecked']:.2f} |")
    lines += ["", "Check sites in the Tamp IR proven unnecessary by range analysis (proven / all):", ""]
    lines += ["| program | overflow `+ - *` | array bounds | integer conversions |", "|---|---|---|---|"]
    for program in programs:
        c = checks[program]
        lines.append(f"| {program} | " + " | ".join(f"{c[k][0]} / {c[k][1]}" for k in c) + " |")
    lines.append("")
    with open(stem + ".md", "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    print("\n".join(lines))


if __name__ == "__main__":
    main()
