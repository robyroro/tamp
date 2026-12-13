"""A/B timing of two compiler builds on benchmark 0's checked programs.

    python -I research/benchmarks/experiments/range-analysis/run.py BASE_TAMP NEW_TAMP [--runs N]

Builds each program's checked variant with both compilers, checks that the
outputs agree, runs each once to warm up and then N times interleaved
(base, new, base, new, ...), and writes results.csv, or the --out file
(every run), next to this script. --dir takes programs from another
directory, such as research/benchmarks/b1/programs. Prints the median time of each build and their ratio.
"""

import argparse
import csv
import os
import statistics
import subprocess
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
PROGRAMS = os.path.abspath(os.path.join(HERE, "..", "..", "programs"))
EXE = ".exe" if os.name == "nt" else ""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("base")
    ap.add_argument("new")
    ap.add_argument("--runs", type=int, default=11)
    ap.add_argument("--programs", default="collatz,sumsq,sieve,fib,dot_i32")
    ap.add_argument("--dir", default=PROGRAMS, help="directory of the programs (default: benchmark 0's)")
    ap.add_argument("--out", default="results.csv", help="CSV file name, written next to this script")
    args = ap.parse_args()
    rows = []
    with tempfile.TemporaryDirectory() as out:
        for program in args.programs.split(","):
            exes = {}
            for label, tamp in [("base", args.base), ("new", args.new)]:
                exes[label] = os.path.join(out, f"{program}-{label}{EXE}")
                subprocess.run([tamp, "build", os.path.join(args.dir, program + ".tamp"), "-o", exes[label]],
                               check=True)
            outs = {subprocess.run([e], capture_output=True, check=True).stdout for e in exes.values()}
            assert len(outs) == 1, (program, outs)
            times = {"base": [], "new": []}
            for i in range(args.runs):
                for label in ("base", "new"):
                    t = time.perf_counter()
                    subprocess.run([exes[label]], capture_output=True, check=True)
                    t = time.perf_counter() - t
                    times[label].append(t)
                    rows.append((program, label, i, f"{t:.6f}"))
            b, n = statistics.median(times["base"]), statistics.median(times["new"])
            print(f"{program:8} base {b:.3f}  new {n:.3f}  new/base {n / b:.3f}", flush=True)
    with open(os.path.join(HERE, args.out), "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["program", "build", "run", "seconds"])
        w.writerows(rows)


if __name__ == "__main__":
    main()
