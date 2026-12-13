"""Tests whether an A/B difference on sieve comes from code placement.

    python -I research/benchmarks/experiments/range-analysis/placement.py BASE_TAMP NEW_TAMP [--runs N]

Prepends an unused function of K statements to benchmark 0's checked
sieve, which shifts every later function in the executable, builds the
result with both compilers, and times them interleaved. Prints the
median time of each build for each K.
"""

import argparse
import os
import statistics
import subprocess
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SIEVE = os.path.abspath(os.path.join(HERE, "..", "..", "programs", "sieve.tamp"))
EXE = ".exe" if os.name == "nt" else ""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("base")
    ap.add_argument("new")
    ap.add_argument("--runs", type=int, default=9)
    args = ap.parse_args()
    with open(SIEVE) as f:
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
            for _ in range(args.runs):
                for label in ("base", "new"):
                    t = time.perf_counter()
                    subprocess.run([exes[label]], capture_output=True, check=True)
                    times[label].append(time.perf_counter() - t)
            b, n = statistics.median(times["base"]), statistics.median(times["new"])
            print(f"pad {k}: base {b:.3f}  new {n:.3f}  new/base {n / b:.3f}", flush=True)


if __name__ == "__main__":
    main()
