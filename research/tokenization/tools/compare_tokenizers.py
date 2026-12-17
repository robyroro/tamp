"""Compare two tokenizer.json files token for token.

Used to check a tokenizer reconstructed from a GGUF file
(extract_gguf_tokenizer.py) against the upstream tokenizer.json of the same
model. Encodes every program of every corpus file, each corpus file whole,
and a fixed set of extra strings (digits, whitespace runs, non-ASCII text,
contractions) with both tokenizers, without special tokens, and reports
every text whose token ids differ.

Usage: python compare_tokenizers.py <reconstructed.json> <upstream.json>

Exits with status 1 if any text differs.
"""

import os
import sys

from tokenizers import Tokenizer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from measure import CORPUS, load_corpus  # noqa: E402

EXTRA = [
    "",
    " ",
    "   \n\n\t  x",
    "0 7 42 1234567 18446744073709551615 0xffffffffffffffff 1.5e-3",
    "i8 i16 i32 i64 u8 u16 u32 u64 f32 f64",
    "fn f(a:i64,b:i64)->i64{if a>=b{a}else{b}}",
    "let x = a +% b; var y = x << 3 >> 1; while y != 0 { y = y - 1; }",
    "I'm sure it's what they'd've said, isn't it? WE'LL SEE.",
    "naïve café — Ünïcödé, 日本語のテキスト, emoji 🎉🚀, ελληνικά, русский",
    "\r\n\r\nline\r\nbreaks\n\n\n",
    "trailing spaces    \n    leading",
    "____ ---- ==== //// \\\\ \"quoted\" 'single' `tick`",
]


def texts():
    out = list(EXTRA)
    corpus = load_corpus()
    for rep in sorted(corpus):
        for name in sorted(corpus[rep]):
            out.append(corpus[rep][name])
    for fname in sorted(os.listdir(CORPUS)):
        if fname.endswith(".txt"):
            with open(os.path.join(CORPUS, fname), encoding="utf-8", newline="") as f:
                out.append(f.read())
    return out


def main():
    a = Tokenizer.from_file(sys.argv[1])
    b = Tokenizer.from_file(sys.argv[2])
    all_texts = texts()
    diffs = 0
    tokens = 0
    for text in all_texts:
        ia = a.encode(text, add_special_tokens=False).ids
        ib = b.encode(text, add_special_tokens=False).ids
        tokens += len(ib)
        if ia != ib:
            diffs += 1
            print(f"DIFF ({len(ia)} vs {len(ib)} tokens): {text[:60]!r}")
    print(f"{len(all_texts)} texts, {tokens} tokens (upstream), {diffs} differ")
    sys.exit(1 if diffs else 0)


if __name__ == "__main__":
    main()
