"""Tables for the repair experiment (repair.py results), as Markdown.

    python -I research/generation/summarize_repair.py results/<pilot>.jsonl results/<repair>.jsonl

Prints, per model and condition (language and diagnostics format): how many
failed programs were repaired after one, two and three rounds and how the
others ended; the same split by the first error of the failed program
(grouping only, other compile errors, runtime failures); the share of all
attempts correct once repairs are counted; and what the first report cost.
"""

import collections
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
GROUPING = {"TAMP-E0202", "TAMP-E0203", "TAMP-E0204"}
CONDITIONS = [("tamp", "human"), ("tamp", "json"), ("rust", "human")]


def load(path):
    with open(os.path.join(HERE, path) if not os.path.isabs(path) else path, encoding="utf-8") as f:
        return [json.loads(line) for line in f]


def kind(chain):
    if chain["start"] != "compile_error":
        return "runtime failure"
    codes = set(chain["start_details"].get("codes", []))
    if chain["lang"] == "tamp" and codes and codes <= GROUPING:
        return "grouping only"
    return "other compile error"


def fixed_by(chain, k):
    return chain["fixed_round"] is not None and chain["fixed_round"] <= k


def main():
    pilot = [r for r in load(sys.argv[1]) if r["outcome"] not in ("api_error", "context_overflow")]
    chains = [c for c in load(sys.argv[2]) if c["final"] != "api_error"]
    models = sorted({c["model"] for c in chains})

    print("Failed programs repaired (cumulative, of the chains), and how the rest ended:\n")
    print("| model | language | diagnostics | chains | round 1 | by round 2 | by round 3 | wrong output | still failing |")
    print("|---|---|---|---|---|---|---|---|---|")
    for m in models:
        for lang, fmt in CONDITIONS:
            cs = [c for c in chains if c["model"] == m and c["lang"] == lang and c["format"] == fmt]
            if not cs:
                continue
            n = len(cs)
            cells = [f"{sum(fixed_by(c, k) for c in cs)} ({100 * sum(fixed_by(c, k) for c in cs) // n}%)" for k in (1, 2, 3)]
            wrong = sum(c["final"] == "wrong_output" for c in cs)
            failing = n - sum(fixed_by(c, 3) for c in cs) - wrong
            print(f"| {m} | {lang} | {fmt} | {n} | " + " | ".join(cells) + f" | {wrong} | {failing} |")

    print("\nRepaired by round 3, by the first error of the failed program:\n")
    print("| model | language | diagnostics | grouping only | other compile error | runtime failure |")
    print("|---|---|---|---|---|---|")
    for m in models:
        for lang, fmt in CONDITIONS:
            cs = [c for c in chains if c["model"] == m and c["lang"] == lang and c["format"] == fmt]
            if not cs:
                continue
            cells = []
            for k in ("grouping only", "other compile error", "runtime failure"):
                sub = [c for c in cs if kind(c) == k]
                cells.append(f"{sum(fixed_by(c, 3) for c in sub)}/{len(sub)}" if sub else "-")
            print(f"| {m} | {lang} | {fmt} | " + " | ".join(cells) + " |")

    print("\nCorrect share of all attempts: first attempt, then with up to one and three repair rounds:\n")
    print("| model | language | diagnostics | first attempt | 1 round | 3 rounds |")
    print("|---|---|---|---|---|---|")
    for m in models:
        for lang, fmt in CONDITIONS:
            attempts = [r for r in pilot if r["model"] == m and r["lang"] == lang]
            cs = [c for c in chains if c["model"] == m and c["lang"] == lang and c["format"] == fmt]
            if not attempts or not cs:
                continue
            n = len(attempts)
            first = sum(r["outcome"] == "correct" for r in attempts)
            cells = [f"{100 * first // n}% ({first}/{n})"]
            for k in (1, 3):
                total = first + sum(fixed_by(c, k) for c in cs)
                cells.append(f"{100 * total // n}% ({total}/{n})")
            print(f"| {m} | {lang} | {fmt} | " + " | ".join(cells) + " |")

    print("\nThe first report: mean length, and mean prompt tokens of the first repair request:\n")
    print("| model | language | diagnostics | report characters | prompt tokens |")
    print("|---|---|---|---|---|")
    for m in models:
        for lang, fmt in CONDITIONS:
            cs = [c for c in chains if c["model"] == m and c["lang"] == lang and c["format"] == fmt and c["rounds"]]
            if not cs:
                continue
            chars = sum(len(c["rounds"][0]["feedback"]) for c in cs) / len(cs)
            toks = [c["rounds"][0]["usage"]["prompt_tokens"] for c in cs if c["rounds"][0].get("usage")]
            print(f"| {m} | {lang} | {fmt} | {chars:.0f} | {sum(toks) / max(1, len(toks)):.0f} |")

    other = collections.Counter(c["final"] for c in chains if c["final"] in ("context_overflow", "no_code"))
    if other:
        print("\nChains that ended without code or over the context: " + ", ".join(f"{k} {v}" for k, v in other.items()))


if __name__ == "__main__":
    main()
