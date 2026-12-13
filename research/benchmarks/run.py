"""Benchmark: cost of Tamp's checked integer arithmetic.

For each program in programs/, four executables are built:

  tamp_checked    programs/<p>.tamp       checked + - * (the default)
  tamp_wrapping   programs/<p>_wrap.tamp  the same program with +% -% *%
  rust_unchecked  programs/<p>.rs         rustc -C opt-level=3 -C overflow-checks=off
  rust_checked    programs/<p>.rs         rustc -C opt-level=3 -C overflow-checks=on

Only overflow checks differ between the two Tamp variants: bounds, division
and conversion checks are present in both, because the language has no way
to turn them off. All four variants must print the same output, or the run
is aborted.

Each executable is run once to warm up, then --runs times. Runs are
interleaved round-robin over all executables of a program so that slow
drift in machine load affects every variant alike. Wall-clock time of the
whole process is measured with time.perf_counter.

Usage (from the repository root, after `cargo build --release`):

    python -I research/benchmarks/run.py [--runs N] [--programs a,b,...]

Writes research/benchmarks/results/<date>-<host-os>-<commit>.csv (every
run) and .md (summary with machine details).
"""

import argparse
import csv
import datetime
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
PROGRAMS = os.path.join(HERE, "programs")
EXE = ".exe" if os.name == "nt" else ""
VARIANTS = ["tamp_checked", "tamp_wrapping", "rust_unchecked", "rust_checked"]


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw)


def cpu_name():
    if os.name == "nt":
        try:
            out = run(["powershell", "-NoProfile", "-Command",
                       "(Get-CimInstance Win32_Processor | Select-Object -First 1).Name"]).stdout
            return out.strip()
        except (OSError, subprocess.CalledProcessError):
            pass
    if sys.platform == "darwin":
        try:
            return run(["sysctl", "-n", "machdep.cpu.brand_string"]).stdout.strip()
        except (OSError, subprocess.CalledProcessError):
            pass
    try:
        with open("/proc/cpuinfo") as f:
            for line in f:
                if line.startswith("model name"):
                    return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def environment(tamp):
    commit = run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT).stdout.strip()
    # Earlier result files do not affect what is measured.
    status = run(["git", "status", "--porcelain", "--", ".", ":!research/benchmarks/results",
                  ":!research/benchmarks/b1/results"], cwd=ROOT)
    dirty = status.stdout.strip() != ""
    return {
        "commit_id": commit,
        "date": datetime.date.today().isoformat(),
        "os": f"{platform.system()} {platform.release()} ({platform.machine()})",
        "cpu": cpu_name(),
        "logical_cpus": str(os.cpu_count()),
        "tamp": run([tamp, "--version"]).stdout.strip(),
        "commit": commit + (" (uncommitted changes)" if dirty else ""),
        "rustc": run(["rustc", "--version"]).stdout.strip(),
        "python": platform.python_version(),
    }


def build(program, tamp, out):
    exes = {}
    for variant, src in [("tamp_checked", f"{program}.tamp"), ("tamp_wrapping", f"{program}_wrap.tamp")]:
        exe = os.path.join(out, f"{program}-{variant}{EXE}")
        run([tamp, "build", os.path.join(PROGRAMS, src), "-o", exe])
        exes[variant] = exe
    for variant, checks in [("rust_unchecked", "off"), ("rust_checked", "on")]:
        exe = os.path.join(out, f"{program}-{variant}{EXE}")
        run(["rustc", "--edition", "2021", "-C", "opt-level=3", "-C", f"overflow-checks={checks}",
             "-C", "debuginfo=0", "-o", exe, os.path.join(PROGRAMS, f"{program}.rs")], cwd=out)
        exes[variant] = exe
    return exes


def time_once(exe):
    start = time.perf_counter()
    p = subprocess.run([exe], capture_output=True, text=True)
    elapsed = time.perf_counter() - start
    if p.returncode != 0:
        raise SystemExit(f"{exe} exited with {p.returncode}: {p.stderr}")
    return elapsed, p.stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=7)
    ap.add_argument("--programs", default="collatz,sumsq,sieve,fib,dot_i32")
    ap.add_argument("--tamp", default=os.path.join(ROOT, "target", "release", f"tamp{EXE}"))
    args = ap.parse_args()

    env = environment(args.tamp)
    programs = args.programs.split(",")
    rows = []
    with tempfile.TemporaryDirectory() as out:
        for program in programs:
            exes = build(program, args.tamp, out)
            outputs = {v: time_once(exes[v])[1] for v in VARIANTS}  # warm-up and output check
            if len(set(outputs.values())) != 1:
                raise SystemExit(f"{program}: variants disagree: {outputs}")
            for i in range(args.runs):
                for v in VARIANTS:
                    t, _ = time_once(exes[v])
                    rows.append((program, v, i, t))
                    print(f"{program:8} {v:15} run {i}: {t:.3f}s", flush=True)

    os.makedirs(os.path.join(HERE, "results"), exist_ok=True)
    stem = os.path.join(
        HERE, "results", f"{env['date']}-{platform.system().lower()}-{env.pop('commit_id')}"
    )
    with open(stem + ".csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["program", "variant", "run", "seconds"])
        for r in rows:
            w.writerow([r[0], r[1], r[2], f"{r[3]:.6f}"])

    lines = [f"# Checked arithmetic benchmark, {env['date']}", ""]
    lines += [f"- {k}: {v}" for k, v in env.items() if k != "date"]
    lines += [f"- runs per variant: {args.runs} (after one warm-up run), interleaved", ""]
    lines += ["Median wall time in seconds (min-max), and the median relative to",
              "`tamp_wrapping`.", ""]
    lines += ["| program | " + " | ".join(VARIANTS) + " | checked / wrapping (Tamp) |",
              "|---|" + "---|" * (len(VARIANTS) + 1)]
    for program in programs:
        cells, med = [], {}
        for v in VARIANTS:
            ts = [r[3] for r in rows if r[0] == program and r[1] == v]
            med[v] = statistics.median(ts)
            cells.append(f"{med[v]:.3f} ({min(ts):.3f}-{max(ts):.3f})")
        ratio = med["tamp_checked"] / med["tamp_wrapping"]
        lines.append(f"| {program} | " + " | ".join(cells) + f" | {ratio:.2f} |")
    lines.append("")
    with open(stem + ".md", "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    print("\n".join(lines))


if __name__ == "__main__":
    main()
