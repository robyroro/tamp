"""Summarize generation-accuracy results.

    python -I research/generation/summarize.py results/<name>.jsonl [...]

Prints Markdown tables: the share of attempts that were correct per model
and language, with the count; outcomes per model and language; Tamp
compile errors by diagnostic code; and how many Tamp attempts failed only
on the grouping rule (every error a TAMP-E0202, E0203 or E0204).
"""

import collections
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUTCOMES = ["correct", "wrong_output", "runtime_error", "compile_error", "timeout", "no_code"]
LANGS = ["tamp", "rust", "python"]
GROUPING = {"TAMP-E0202", "TAMP-E0203", "TAMP-E0204"}


def main():
    rows = []
    for path in sys.argv[1:]:
        with open(os.path.join(HERE, path) if not os.path.isabs(path) else path, encoding="utf-8") as f:
            rows += [json.loads(line) for line in f]
    # Not attempts of the model: the server failed, or dropped the prompt.
    rows = [r for r in rows if r["outcome"] not in ("api_error", "context_overflow")]
    models = sorted({r["model"] for r in rows})

    print("Correct (share of attempts, correct / attempts):\n")
    print("| model | " + " | ".join(LANGS) + " |")
    print("|---|" + "---|" * len(LANGS))
    for m in models:
        cells = []
        for lang in LANGS:
            rs = [r for r in rows if r["model"] == m and r["lang"] == lang]
            ok = sum(r["outcome"] == "correct" for r in rs)
            cells.append(f"{ok / len(rs):.0%} ({ok}/{len(rs)})" if rs else "-")
        print(f"| {m} | " + " | ".join(cells) + " |")

    print("\nOutcomes:\n")
    print("| model | language | " + " | ".join(OUTCOMES) + " |")
    print("|---|---|" + "---|" * len(OUTCOMES))
    for m in models:
        for lang in LANGS:
            rs = [r for r in rows if r["model"] == m and r["lang"] == lang]
            if not rs:
                continue
            c = collections.Counter(r["outcome"] for r in rs)
            print(f"| {m} | {lang} | " + " | ".join(str(c[o]) for o in OUTCOMES) + " |")

    print("\nTamp compile errors by code (attempts in which the code occurs):\n")
    print("| model | " + " | ".join(["code", "attempts"]) + " |")
    print("|---|---|---|")
    for m in models:
        c = collections.Counter()
        for r in rows:
            if r["model"] == m and r["lang"] == "tamp" and r["outcome"] == "compile_error":
                for code in set(r["details"].get("codes", [])):
                    c[code] += 1
        for code, k in c.most_common():
            print(f"| {m} | {code} | {k} |")

    print("\nTamp attempts whose only errors are grouping errors (E0202-E0204):\n")
    print("| model | grouping only | any grouping error | Tamp attempts |")
    print("|---|---|---|---|")
    for m in models:
        rs = [r for r in rows if r["model"] == m and r["lang"] == "tamp"]
        only = sum(1 for r in rs if r["outcome"] == "compile_error" and r["details"].get("codes")
                   and set(r["details"]["codes"]) <= GROUPING)
        anyg = sum(1 for r in rs if r["outcome"] == "compile_error" and set(r["details"].get("codes", [])) & GROUPING)
        print(f"| {m} | {only} | {anyg} | {len(rs)} |")

    print("\nPer task (correct / attempts, all models):\n")
    tasks = sorted({r["task"] for r in rows})
    print("| task | " + " | ".join(LANGS) + " |")
    print("|---|" + "---|" * len(LANGS))
    for t in tasks:
        cells = []
        for lang in LANGS:
            rs = [r for r in rows if r["task"] == t and r["lang"] == lang]
            cells.append(f"{sum(r['outcome'] == 'correct' for r in rs)}/{len(rs)}" if rs else "-")
        print(f"| {t} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    main()
