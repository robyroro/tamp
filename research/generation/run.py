"""Generation-accuracy experiment: ask models for programs, run them, score.

    python -I research/generation/run.py --model qwen2.5:7b --samples 3 --out results/<name>.jsonl

For every model, language (Tamp, Rust, Python), task (tasks.json) and
sample, sends one chat request to an OpenAI-compatible API (default: a local
Ollama server), extracts the first fenced code block of the reply, builds
and runs it, and compares its standard output with the reference output
(references/<task>.py, run once at start-up). Appends one JSON line per
attempt to the --out file; attempts already in that file are skipped, so an
interrupted run continues where it stopped.

Outcomes: correct, wrong_output, runtime_error (non-zero exit: a Tamp trap,
a Rust panic, a Python exception), compile_error (Tamp diagnostics or rustc
errors; Python syntax errors count as runtime_error), timeout, no_code (no
code block and no plausible code in the reply), api_error, and
context_overflow: the prompt and reply together used more tokens than
--context, the server's context length. Ollama then drops the start of the
conversation (the system message and the task) and goes on generating, so
the attempt says nothing about the model; it is recorded, not scored. Set
--context to the context length the server gives the model (Ollama:
`ollama ps`, or a Modelfile with `PARAMETER num_ctx`), larger than the
prompt plus --max-tokens.

The prompts differ only in the language name, one sentence of toolchain
constraints for Rust and Python, and, for Tamp, the language guide
(guide_tamp.md) in the system message: models have seen Rust and Python,
not Tamp.

Generated programs run on this machine with the user's rights, with only a
timeout as protection. Tamp programs can do nothing but compute and print;
Rust and Python programs can do anything.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
EXE = ".exe" if os.name == "nt" else ""

LANGS = {
    "tamp": ("Tamp", ""),
    "rust": ("Rust", " Use only the standard library; the program is compiled with rustc as a single file."),
    "python": ("Python", " Use only the standard library."),
}
SYSTEM = "You are a careful programmer. You write complete, correct programs."
USER = (
    "{task}\n\nWrite a complete {lang} program that computes the answer and prints it to "
    "standard output, one value per line, with nothing else in the output. Do not hard-code "
    "the answer.{extra} Reply with the whole program in one fenced code block."
)
TIMEOUTS = {"compile": 120, "run": 60}


def system_prompt(lang):
    if lang != "tamp":
        return SYSTEM
    with open(os.path.join(HERE, "guide_tamp.md"), encoding="utf-8") as f:
        guide = f.read()
    return SYSTEM + "\n\nThe user will ask for a program in Tamp. This is the complete description of the language:\n\n" + guide


def guide_sha256():
    """SHA-256 of the Tamp guide, recorded with every Tamp attempt."""
    with open(os.path.join(HERE, "guide_tamp.md"), "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def user_prompt(task, lang):
    name, extra = LANGS[lang]
    return USER.format(task=task["prompt"], lang=name, extra=extra)


def normalize(text):
    lines = [line.rstrip() for line in text.replace("\r\n", "\n").split("\n")]
    while lines and not lines[-1]:
        lines.pop()
    return "\n".join(lines)


def extract_code(reply):
    """The first fenced code block, or the whole reply if it has none."""
    m = re.search(r"```[^\n`]*\n(.*?)```", reply, re.S)
    if m:
        return m.group(1)
    m = re.search(r"```[^\n`]*\n(.*)", reply, re.S)  # unterminated block
    if m:
        return m.group(1)
    return reply if reply.strip() else None


def chat(api, model, system, user, args, seed):
    body = {
        "model": model,
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "temperature": args.temperature,
        "seed": seed,
        "max_tokens": args.max_tokens,
    }
    if args.reasoning_effort:
        body["reasoning_effort"] = args.reasoning_effort
    req = urllib.request.Request(
        api.rstrip("/") + "/chat/completions",
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=args.request_timeout) as r:
        return json.load(r)


def run_proc(cmd, timeout, cwd):
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout, cwd=cwd)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        return None, "", ""


def evaluate(lang, code, expected, tamp):
    """Returns (outcome, details)."""
    work = tempfile.mkdtemp(prefix="tamp-gen-")
    try:
        if lang == "tamp":
            src = os.path.join(work, "main.tamp")
            with open(src, "w", encoding="utf-8", newline="\n") as f:
                f.write(code)
            status, out, err = run_proc([tamp, "run", "--diagnostics=json", src], TIMEOUTS["compile"] + TIMEOUTS["run"], work)
            if status is None:
                return "timeout", {}
            codes, compiled = [], True
            for line in err.splitlines():
                if not line.startswith("{"):
                    continue
                try:
                    d = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if d.get("schema") == "tamp.diagnostic" and d.get("severity") == "error":
                    codes.append(d["code"])
                if d.get("schema") == "tamp.summary" and d.get("status") != "ok":
                    compiled = False
            if not compiled:
                return "compile_error", {"codes": codes}
            trap = re.search(r"tamp: trap: (\w+)", err)
            if status != 0:
                return "runtime_error", {"status": status, "trap": trap.group(1) if trap else None}
        elif lang == "rust":
            src = os.path.join(work, "main.rs")
            exe = os.path.join(work, "main" + EXE)
            with open(src, "w", encoding="utf-8", newline="\n") as f:
                f.write(code)
            # Debug build: overflow checks on, as in Tamp.
            status, _, err = run_proc(["rustc", "--edition", "2021", "-o", exe, src], TIMEOUTS["compile"], work)
            if status is None:
                return "timeout", {"stage": "compile"}
            if status != 0:
                codes = sorted(set(re.findall(r"error\[(E\d+)\]", err)))
                return "compile_error", {"codes": codes}
            status, out, err = run_proc([exe], TIMEOUTS["run"], work)
            if status is None:
                return "timeout", {}
            if status != 0:
                # The panic message names the source file: keep the
                # machine's paths out of the results.
                return "runtime_error", {"status": status, "stderr": err.replace(work, "<work>")[-300:]}
        else:
            src = os.path.join(work, "main.py")
            with open(src, "w", encoding="utf-8", newline="\n") as f:
                f.write(code)
            status, out, err = run_proc([sys.executable, "-I", src], TIMEOUTS["run"], work)
            if status is None:
                return "timeout", {}
            if status != 0:
                last = err.strip().splitlines()[-1] if err.strip() else ""
                return "runtime_error", {"status": status, "error": last[:200]}
        if normalize(out) == expected:
            return "correct", {}
        return "wrong_output", {"stdout": out[:300]}
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--api", default="http://localhost:11434/v1")
    ap.add_argument("--model", action="append", required=True)
    ap.add_argument("--langs", default="tamp,rust,python")
    ap.add_argument("--tasks", default="", help="comma-separated task ids (default: all)")
    ap.add_argument("--samples", type=int, default=1)
    ap.add_argument("--temperature", type=float, default=0.7)
    ap.add_argument("--max-tokens", type=int, default=8192)
    ap.add_argument("--request-timeout", type=int, default=1800)
    ap.add_argument("--context", type=int, required=True,
                    help="the server's context length for the model, in tokens")
    ap.add_argument("--reasoning-effort", default="",
                    help="passed to the API as reasoning_effort (e.g. none to turn thinking off)")
    ap.add_argument("--tamp", default=os.path.join(ROOT, "target", "release", "tamp" + EXE))
    ap.add_argument("--out", required=True, help="JSON Lines file, relative to this directory")
    args = ap.parse_args()
    if args.max_tokens + 1500 > args.context:
        ap.error(f"--context {args.context} leaves no room for the prompt (up to about 1,500 tokens) and --max-tokens {args.max_tokens}")

    with open(os.path.join(HERE, "tasks.json"), encoding="utf-8") as f:
        tasks = json.load(f)
    if args.tasks:
        wanted = set(args.tasks.split(","))
        tasks = [t for t in tasks if t["id"] in wanted]
    expected = {}
    for t in tasks:
        status, out, err = run_proc([sys.executable, "-I", os.path.join(HERE, "references", t["id"] + ".py")], 120, HERE)
        assert status == 0, (t["id"], err)
        expected[t["id"]] = normalize(out)

    out_path = os.path.join(HERE, args.out)
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    done = set()
    if os.path.exists(out_path):
        with open(out_path, encoding="utf-8") as f:
            for line in f:
                r = json.loads(line)
                if r["outcome"] != "api_error":
                    done.add((r["model"], r["lang"], r["task"], r["sample"]))

    guide_hash = guide_sha256()
    langs = args.langs.split(",")
    total = len(args.model) * len(langs) * len(tasks) * args.samples
    n = 0
    with open(out_path, "a", encoding="utf-8", newline="\n") as log:
        for model in args.model:
            for sample in range(args.samples):
                for lang in langs:
                    system = system_prompt(lang)
                    for t in tasks:
                        n += 1
                        key = (model, lang, t["id"], sample)
                        if key in done:
                            continue
                        user = user_prompt(t, lang)
                        rec = {"model": model, "lang": lang, "task": t["id"], "sample": sample,
                               "temperature": args.temperature, "seed": sample, "context": args.context}
                        if lang == "tamp":
                            rec["guide_sha256"] = guide_hash
                        if args.reasoning_effort:
                            rec["reasoning_effort"] = args.reasoning_effort
                        start = time.time()
                        try:
                            resp = chat(args.api, model, system, user, args, seed=sample)
                        except urllib.error.HTTPError as e:
                            body = e.read().decode("utf-8", "replace")[:300]
                            # Ollama aborts a reply stuck repeating itself: the
                            # model's failure, recorded as an attempt without code.
                            outcome = "no_code" if "repeat limit" in body else "api_error"
                            rec.update(outcome=outcome, seconds=round(time.time() - start, 1),
                                       details={"error": body})
                            log.write(json.dumps(rec) + "\n")
                            log.flush()
                            print(f"[{n}/{total}] {model} {lang} {t['id']} #{sample}: {outcome} {body[:80]}", flush=True)
                            continue
                        except (urllib.error.URLError, TimeoutError, OSError) as e:
                            rec.update(outcome="api_error", error=str(e)[:200])
                            log.write(json.dumps(rec) + "\n")
                            log.flush()
                            print(f"[{n}/{total}] {model} {lang} {t['id']} #{sample}: api_error {e}", flush=True)
                            continue
                        rec["seconds"] = round(time.time() - start, 1)
                        msg = resp["choices"][0]["message"]
                        reply = msg.get("content") or ""
                        rec["finish_reason"] = resp["choices"][0].get("finish_reason")
                        rec["usage"] = resp.get("usage")
                        rec["reasoning_chars"] = len(msg.get("reasoning") or msg.get("reasoning_content") or "")
                        code = extract_code(reply)
                        rec["reply"] = reply
                        used = (rec["usage"] or {}).get("total_tokens", 0)
                        if used > args.context:
                            outcome, details = "context_overflow", {"tokens": used}
                        elif code is None:
                            outcome, details = "no_code", {}
                        else:
                            outcome, details = evaluate(lang, code, expected[t["id"]], args.tamp)
                        rec["outcome"] = outcome
                        rec["details"] = details
                        log.write(json.dumps(rec) + "\n")
                        log.flush()
                        extra = f" {details.get('codes') or details.get('trap') or ''}" if details else ""
                        print(f"[{n}/{total}] {model} {lang} {t['id']} #{sample}: {outcome}{extra} ({rec['seconds']}s)", flush=True)


if __name__ == "__main__":
    main()
