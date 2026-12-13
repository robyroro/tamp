"""Reconstruct a Hugging Face `tokenizers` tokenizer from the vocabulary stored
in a local GGUF model file.

Only the tokenizer metadata is read; model weights are never loaded. The
resulting tokenizer.json is written to a cache directory that is excluded from
version control, because vocabularies are derived from third-party model files
with their own licenses.

Supported GGUF tokenizer families:

* ``gpt2`` model with ``qwen2`` pre-tokenizer (Qwen2.5, Qwen3): byte-level BPE
  with the regex split published in the upstream Qwen tokenizer.json.
* ``gemma4`` (Gemma 4): SentencePiece-style BPE over the whole string, with
  spaces replaced by U+2581 and byte fallback, following the Gemma converter in
  Hugging Face transformers.

The reconstruction is validated only by the self-checks in this script
(round-trip decoding). See research/tokenization/README.md for the limitations.

Usage: python extract_gguf_tokenizer.py <model.gguf> <out/tokenizer.json>
"""

import hashlib
import json
import sys

from gguf import GGUFReader
from tokenizers import Regex, Tokenizer, decoders, models, normalizers, pre_tokenizers

QWEN2_PATTERN = (
    r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*"
    r"|\s*[\r\n]+|\s+(?!\S)|\s+"
)


def field(reader, key):
    f = reader.fields.get(key)
    return None if f is None else f.contents()


def build(path):
    reader = GGUFReader(path)
    model = field(reader, "tokenizer.ggml.model")
    pre = field(reader, "tokenizer.ggml.pre")
    tokens = field(reader, "tokenizer.ggml.tokens")
    merges = [tuple(m.split(" ", 1)) for m in field(reader, "tokenizer.ggml.merges")]
    vocab = {}
    for i, t in enumerate(tokens):
        vocab.setdefault(t, i)

    if model == "gpt2" and pre == "qwen2":
        tok = Tokenizer(models.BPE(vocab=vocab, merges=merges, byte_fallback=False))
        tok.normalizer = normalizers.NFC()
        tok.pre_tokenizer = pre_tokenizers.Sequence(
            [
                pre_tokenizers.Split(Regex(QWEN2_PATTERN), behavior="isolated", invert=False),
                pre_tokenizers.ByteLevel(add_prefix_space=False, use_regex=False),
            ]
        )
        tok.decoder = decoders.ByteLevel()
    elif model == "gemma4":
        tok = Tokenizer(models.BPE(vocab=vocab, merges=merges, byte_fallback=True, fuse_unk=True))
        tok.normalizer = normalizers.Replace(" ", "▁")
        tok.decoder = decoders.Sequence(
            [decoders.Replace("▁", " "), decoders.ByteFallback(), decoders.Fuse()]
        )
    else:
        raise SystemExit(f"unsupported tokenizer family: model={model} pre={pre}")

    info = {
        "general.name": field(reader, "general.name"),
        "tokenizer.ggml.model": model,
        "tokenizer.ggml.pre": pre,
        "vocab_size": len(tokens),
        "merges": len(merges),
    }
    return tok, info


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(1 << 24)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def self_check(tok):
    samples = [
        "fn add(a:i64,b:i64)->i64{a+b}",
        "def f(x):\n    return x + 1\n",
        "(fn fib ((n i64)) i64 (if (< n 2) n 0))",
        "F g($0,$1)i64{$0%$1}",
    ]
    for s in samples:
        ids = tok.encode(s).ids
        back = tok.decode(ids)
        if back != s:
            raise SystemExit(f"round-trip failed for {s!r}: got {back!r}")


def main():
    src, out = sys.argv[1], sys.argv[2]
    tok, info = build(src)
    self_check(tok)
    info["source_sha256"] = sha256(src)
    tok.save(out)
    with open(out + ".meta.json", "w", encoding="utf-8") as f:
        json.dump(info, f, indent=2, sort_keys=True)
    print(json.dumps(info, sort_keys=True))


if __name__ == "__main__":
    main()
