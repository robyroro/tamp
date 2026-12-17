"""Count tokens for every program in every corpus file with every tokenizer.

Corpus files live in ../corpus/*.txt. Each file holds one representation; a
program starts at a line of the form ``#=== <name>`` and runs until the next
such line. The program text is measured without the marker line and without
the trailing newline.

Usage: python measure.py <tokenizer> [<tokenizer> ...]

Each tokenizer is a Hugging Face tokenizer.json, labelled with its file name
(``qwen3.json`` is ``qwen3``), or ``<label>=<tokenizer.json>``, or
``<label>=tiktoken:<encoding>`` for an OpenAI encoding through the tiktoken
package (which downloads its vocabulary on first use; set
TIKTOKEN_CACHE_DIR to keep it in ../.cache/).

Writes ../results/tokens.csv, or the file named by ``--out <name>``, (raw
per-program measurements; ``tokenizer_sha256_16`` identifies the
tokenizer.json file or, for tiktoken, the vocabulary) and prints a
summary table (total tokens per representation and tokenizer, and the ratio to
the Rust baseline) to stdout.
"""

import csv
import hashlib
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


def load_tokenizer(arg):
    """Returns (label, encode function, digest of the vocabulary)."""
    label, _, source = arg.rpartition("=")
    if source.startswith("tiktoken:"):
        import tiktoken

        enc = tiktoken.get_encoding(source[len("tiktoken:") :])
        h = hashlib.sha256()
        for token, rank in sorted(enc._mergeable_ranks.items(), key=lambda kv: kv[1]):
            h.update(rank.to_bytes(4, "little") + len(token).to_bytes(2, "little") + token)
        return label or enc.name, lambda text: len(enc.encode(text, disallowed_special=())), h.hexdigest()[:16]
    with open(source, "rb") as f:
        digest = hashlib.sha256(f.read()).hexdigest()[:16]
    tok = Tokenizer.from_file(source)
    label = label or os.path.basename(source)[: -len(".json")]
    return label, lambda text: len(tok.encode(text, add_special_tokens=False).ids), digest


def main():
    args = sys.argv[1:]
    out = "tokens.csv"
    if len(args) >= 2 and args[0] == "--out":
        out, args = args[1], args[2:]
    tokenizers = [load_tokenizer(arg) for arg in args]

    corpus = load_corpus()
    names = sorted(corpus["rust"].keys())
    for rep, programs in corpus.items():
        if sorted(programs.keys()) != names:
            raise SystemExit(f"{rep}: program set differs from rust baseline")

    os.makedirs(RESULTS, exist_ok=True)
    totals = {}
    with open(os.path.join(RESULTS, out), "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["tokenizer", "tokenizer_sha256_16", "representation", "program", "chars", "tokens"])
        for label, count, digest in tokenizers:
            for rep in sorted(corpus):
                for name in names:
                    text = corpus[rep][name]
                    n = count(text)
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
