"""What the grouping rule cost: repair grouping errors with conventional precedence.

    python -I research/generation/grouping_repair.py results/<name>.jsonl

For every Tamp attempt that failed to compile with a grouping error
(TAMP-E0202, mixed operator groups; TAMP-E0204, mixed `&&` and `||`),
repeatedly applies the one of the compiler's two suggested groupings that
matches the precedence of C, Rust and Python (`*` over `+` over `<<` over
`&` over `^` over `|`; `&&` over `||`), until the program has no grouping
error left, then builds and runs it as run.py does. Chained comparisons
(TAMP-E0203) have no conventional meaning and are left alone.

Prints, per model, how many attempts had grouping errors, how many compile
after the repair, and how many are then correct: an upper bound on what
the rule cost, since a model that knew the rule might also have written
other code.
"""

import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import run  # noqa: E402

PREC = {"*": 5, "/": 5, "%": 5, "*%": 5, "+": 4, "-": 4, "+%": 4, "-%": 4,
        "<<": 3, ">>": 3, "&": 2, "^": 1, "|": 0}
CHAIN = {"*,/,%": 5, "+/-": 4, "<</>>": 3, "&": 2, "^": 1, "|": 0}
REPAIRABLE = {"TAMP-E0202", "TAMP-E0204"}


def diagnostics(tamp, code):
    d = tempfile.mkdtemp(prefix="tamp-repair-")
    p = os.path.join(d, "main.tamp")
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        f.write(code)
    err = subprocess.run([tamp, "check", "--diagnostics=json", p], capture_output=True).stderr.decode("utf-8", "replace")
    os.remove(p)
    os.rmdir(d)
    out = []
    for line in err.splitlines():
        j = json.loads(line)
        if j.get("schema") == "tamp.diagnostic" and j["severity"] == "error":
            out.append(j)
    return out


def choose(d, src):
    """Index of the conventional suggestion: 0 groups left, 1 groups right."""
    if d["code"] == "TAMP-E0202":
        msg = d["message"]  # "`*` cannot follow a `+/-` chain without parentheses"
        op = msg.split("`")[1]
        chain = msg.split("`")[3]
        return 1 if PREC[op] > CHAIN[chain] else 0
    # TAMP-E0204: the operator that follows the chain is the first token
    # after the chain's last operand, where the left suggestion closes its
    # parenthesis. `a&&b||c` groups left, `a||b&&c` groups right.
    end = d["suggestions"][0]["edits"][1]["start"]
    following = src[end:].lstrip()[:2]
    return 0 if following == b"||" else 1


def repair(tamp, code):
    """Returns (repaired code, remaining error codes, number of repairs)."""
    src = code.encode("utf-8")
    for n in range(100):
        diags = diagnostics(tamp, src.decode("utf-8"))
        fix = next((d for d in diags if d["code"] in REPAIRABLE and len(d["suggestions"]) == 2), None)
        if fix is None:
            return src.decode("utf-8"), [d["code"] for d in diags], n
        edits = fix["suggestions"][choose(fix, src)]["edits"]
        for e in sorted(edits, key=lambda e: e["start"], reverse=True):
            src = src[:e["start"]] + e["text"].encode("utf-8") + src[e["end"]:]
    return src.decode("utf-8"), ["too many repairs"], 100


def main():
    tamp = os.path.join(run.ROOT, "target", "release", "tamp" + run.EXE)
    with open(os.path.join(HERE, "tasks.json"), encoding="utf-8") as f:
        tasks = {t["id"]: t for t in json.load(f)}
    expected = {}
    rows = []
    for path in sys.argv[1:]:
        with open(os.path.join(HERE, path), encoding="utf-8") as f:
            rows += [json.loads(line) for line in f]
    stats = {}
    for r in rows:
        if r["lang"] != "tamp" or r["outcome"] != "compile_error":
            continue
        codes = set(r["details"].get("codes", []))
        if not codes & REPAIRABLE:
            continue
        if r["task"] not in expected:
            _, out, _ = run.run_proc([sys.executable, "-I", os.path.join(HERE, "references", r["task"] + ".py")], 120, HERE)
            expected[r["task"]] = run.normalize(out)
        s = stats.setdefault(r["model"], {"attempts": 0, "repairs": 0, "compile": 0, "correct": 0, "other": {}})
        s["attempts"] += 1
        code, remaining, n = repair(tamp, run.extract_code(r["reply"]))
        s["repairs"] += n
        if remaining:
            for c in set(remaining):
                s["other"][c] = s["other"].get(c, 0) + 1
            continue
        s["compile"] += 1
        outcome, _ = run.evaluate("tamp", code, expected[r["task"]], tamp)
        s["correct"] += outcome == "correct"
    print("| model | attempts with grouping errors | parentheses added | compile after repair | correct after repair | errors left in the others |")
    print("|---|---|---|---|---|---|")
    for m, s in sorted(stats.items()):
        other = ", ".join(f"{c} ({k})" for c, k in sorted(s["other"].items(), key=lambda kv: -kv[1]))
        print(f"| {m} | {s['attempts']} | {s['repairs']} | {s['compile']} | {s['correct']} | {other} |")


if __name__ == "__main__":
    main()
