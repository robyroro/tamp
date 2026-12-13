"""Times the four sumsq variants in this directory with one compiler build.

    python -I research/benchmarks/experiments/mul64-fast-path/run.py <label> [--runs N]

Builds each .tamp file with target/release/tamp, checks that all print the
same output, runs each once to warm up and then N times interleaved, and
writes results-<label>.csv (every run) next to this script.
"""

import argparse
import csv
import os
import statistics
import subprocess
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
EXE = ".exe" if os.name == "nt" else ""
VARIANTS = ["checked", "mul_wrapping", "add_wrapping", "wrapping"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("label")
    ap.add_argument("--runs", type=int, default=9)
    args = ap.parse_args()
    tamp = os.path.join(ROOT, "target", "release", f"tamp{EXE}")
    rows = []
    with tempfile.TemporaryDirectory() as out:
        exes = {}
        for v in VARIANTS:
            exes[v] = os.path.join(out, v + EXE)
            subprocess.run([tamp, "build", os.path.join(HERE, v + ".tamp"), "-o", exes[v]], check=True)
        outputs = {subprocess.run([exes[v]], capture_output=True, check=True).stdout for v in VARIANTS}
        assert len(outputs) == 1, outputs
        for i in range(args.runs):
            for v in VARIANTS:
                t = time.perf_counter()
                subprocess.run([exes[v]], capture_output=True, check=True)
                rows.append((v, i, time.perf_counter() - t))
    with open(os.path.join(HERE, f"results-{args.label}.csv"), "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["variant", "run", "seconds"])
        for v, i, t in rows:
            w.writerow([v, i, f"{t:.6f}"])
    for v in VARIANTS:
        ts = [t for (w, _, t) in rows if w == v]
        print(f"{args.label:10} {v:13} median {statistics.median(ts):.3f}s  range {min(ts):.3f}-{max(ts):.3f}")


if __name__ == "__main__":
    main()
