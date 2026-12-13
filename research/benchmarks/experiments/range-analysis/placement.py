"""Tests whether an A/B difference comes from code placement.

    python -I research/benchmarks/experiments/range-analysis/placement.py BASE_TAMP NEW_TAMP [--program NAME] [--runs N]

Prepends an unused function of K statements to one of benchmark 0's
programs (default: sieve; --dir for another directory), which shifts every later function in the
executable, builds the result with both compilers, and times them
interleaved. Prints the median time of each build for each K.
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
    ap.add_argument("--program", default="sieve")
    ap.add_argument("--runs", type=int, default=9)
    ap.add_argument("--dir", default=PROGRAMS, help="directory of the programs (default: benchmark 0's)")
    ap.add_argument("--out", help="also write every run to this CSV file, next to this script")
    args = ap.parse_args()
    rows = []
    with open(os.path.join(args.dir, args.program + ".tamp")) as f:
        prog = f.read()
    with tempfile.TemporaryDirectory() as out:
        for k in [0, 1, 2, 3, 5, 8]:
            pad = "fn pad()->i64{var x=0;" + "x=x+%1;" * k + "x}\n" if k else ""
            src = os.path.join(out, f"sieve{k}.tamp")
            with open(src, "w") as f:
                f.write(pad + prog)
            exes = {}
            for label, tamp in [("base", args.base), ("new", args.new)]:
                exes[label] = os.path.join(out, f"sieve{k}-{label}{EXE}")
                subprocess.run([tamp, "build", src, "-o", exes[label]], check=True)
            times = {"base": [], "new": []}
            for i in range(args.runs):
                for label in ("base", "new"):
                    t = time.perf_counter()
                    subprocess.run([exes[label]], capture_output=True, check=True)
                    t = time.perf_counter() - t
                    times[label].append(t)
                    rows.append((args.program, k, label, i, f"{t:.6f}"))
            b, n = statistics.median(times["base"]), statistics.median(times["new"])
            print(f"pad {k}: base {b:.3f}  new {n:.3f}  new/base {n / b:.3f}", flush=True)
    if args.out:
        with open(os.path.join(HERE, args.out), "w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["program", "pad", "build", "run", "seconds"])
            w.writerows(rows)


if __name__ == "__main__":
    main()
