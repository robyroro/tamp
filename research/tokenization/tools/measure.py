"""Count tokens for every program in every corpus file with every tokenizer.

Corpus files live in ../corpus/*.txt. Each file holds one representation; a
program starts at a line of the form ``#=== <name>`` and runs until the next
such line. The program text is measured without the marker line and without
the trailing newline.

Usage: python measure.py <tokenizer.json> [<tokenizer.json> ...]

Writes ../results/tokens.csv (raw per-program measurements) and prints a
summary table (total tokens per representation and tokenizer, and the ratio to
the Rust baseline) to stdout.
"""

import csv
import hashlib
import json
import os
import sys

from tokenizers import Tokenizer

HERE = os.path.dirname(os.path.abspath(__file__))
CORPUS = os.path.join(HERE, "..", "corpus")
RESULTS = os.path.join(HERE, "..", "results")


def load_corpus():
    corpus = {}
    for fname in sorted(os.listdir(CORPUS)):
        if not fname.endswith(".txt"):
            continue
        rep = fname[:-4]
        programs = {}
        name, lines = None, []
        with open(os.path.join(CORPUS, fname), encoding="utf-8", newline="") as f:
            for line in f.read().split("\n"):
                if line.startswith("#=== "):
                    if name is not None:
                        programs[name] = "\n".join(lines).rstrip("\n")
                    name, lines = line[5:].strip(), []
                else:
                    lines.append(line)
        if name is not None:
            programs[name] = "\n".join(lines).rstrip("\n")
        corpus[rep] = programs
    return corpus


def main():
    tokenizers = []
    for path in sys.argv[1:]:
        with open(path + ".meta.json", encoding="utf-8") as f:
            meta = json.load(f)
        with open(path, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()[:16]
        label = os.path.basename(path)[: -len(".json")]
        tokenizers.append((label, Tokenizer.from_file(path), meta, digest))

    corpus = load_corpus()
    names = sorted(corpus["rust"].keys())
    for rep, programs in corpus.items():
        if sorted(programs.keys()) != names:
            raise SystemExit(f"{rep}: program set differs from rust baseline")

    os.makedirs(RESULTS, exist_ok=True)
    totals = {}
    with open(os.path.join(RESULTS, "tokens.csv"), "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["tokenizer", "tokenizer_json_sha256_16", "representation", "program", "chars", "tokens"])
        for label, tok, _meta, digest in tokenizers:
            for rep in sorted(corpus):
                for name in names:
                    text = corpus[rep][name]
                    n = len(tok.encode(text, add_special_tokens=False).ids)
                    w.writerow([label, digest, rep, name, len(text), n])
                    totals[(label, rep)] = totals.get((label, rep), 0) + n
            for rep in corpus:
                chars = sum(len(t) for t in corpus[rep].values())
                totals[("chars", rep)] = chars

    reps = sorted(corpus, key=lambda r: totals[(tokenizers[0][0], r)])
    header = ["representation", "chars"] + [t[0] for t in tokenizers] + [f"{t[0]} vs rust" for t in tokenizers]
    print("| " + " | ".join(header) + " |")
    print("|" + "---|" * len(header))
    for rep in reps:
        row = [rep, str(totals[("chars", rep)])]
        row += [str(totals[(t[0], rep)]) for t in tokenizers]
        row += [f"{totals[(t[0], rep)] / totals[(t[0], 'rust')]:.2f}" for t in tokenizers]
        print("| " + " | ".join(row) + " |")


if __name__ == "__main__":
    main()
