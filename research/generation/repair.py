"""Repair experiment (research question 3): give a failed program its diagnostics.

    python -I research/generation/repair.py --from results/<pilot>.jsonl \
        --model qwen2.5:7b --context 4096 --max-tokens 2048 --out results/<name>.jsonl

Starts from every Tamp and Rust attempt of the given model in the pilot
results that failed to build or failed when run (compile_error,
runtime_error, timeout). Continues the same conversation: the original
prompt and reply, then a message with what the toolchain reported, asking
for the whole corrected program. The new program is scored as run.py
scores it; if it still fails to build or run, the new report goes back,
up to --rounds times. A program that builds, runs and prints a wrong
answer ends the chain: the model is never shown the expected output.

Each failed Tamp attempt is repaired twice, once per diagnostics format:

- human: `tamp check` with its default, readable diagnostics, as a person
  would see them;
- json: `tamp check --diagnostics=json`, the JSON Lines format with byte
  spans and machine-applicable edit suggestions, with one sentence that
  says what the offsets are.

Rust attempts are repaired once, with rustc's readable diagnostics, as a
baseline. A runtime failure is reported the same way in every condition:
the program's standard error and exit status (a Tamp trap names its kind,
not its location; a Rust panic names the line).

Programs are built in a temporary directory under relative names
(main.tamp, main.rs), so the reports hold no paths of this machine.
Appends one JSON line per chain; chains already in the --out file are
skipped. Generated programs run with the user's rights, as in run.py.
"""

import argparse
import json
import os
import shutil
import sys
import tempfile
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import run  # noqa: E402

FAILED = ("compile_error", "runtime_error", "timeout")
JSON_NOTE = (
    "The diagnostics are JSON Lines, one object per line. `start` and `end` are byte "
    "offsets into the program; each suggestion's `edits` replace the bytes from `start` "
    "to `end` with `text`."
)
ASK = "Fix the program. Reply with the whole corrected program in one fenced code block."


def report(lang, fmt, code, outcome, tamp):
    """What the toolchain says about a failed program, as the next user message."""
    if outcome == "no_code":
        return "Your reply has no program in a fenced code block. " + ASK
    if outcome == "timeout":
        return f"The program did not finish within {run.TIMEOUTS['run']} seconds. " + ASK
    work = tempfile.mkdtemp(prefix="tamp-repair-")
    try:
        src = "main.tamp" if lang == "tamp" else "main.rs"
        with open(os.path.join(work, src), "w", encoding="utf-8", newline="\n") as f:
            f.write(code)
        if lang == "tamp":
            flag = "--diagnostics=json" if fmt == "json" else "--diagnostics=human"
            status, _, err = run.run_proc([tamp, "check", flag, src], run.TIMEOUTS["compile"], work)
            if status != 0:
                note = "\n\n" + JSON_NOTE if fmt == "json" else ""
                return f"The program does not compile. `tamp check` reported:\n\n```\n{err.strip()}\n```{note}\n\n{ASK}"
            status, _, err = run.run_proc([tamp, "run", src], run.TIMEOUTS["compile"] + run.TIMEOUTS["run"], work)
        else:
            exe = "main" + run.EXE
            status, _, err = run.run_proc(["rustc", "--edition", "2021", "-o", exe, src], run.TIMEOUTS["compile"], work)
            if status != 0:
                return f"The program does not compile. `rustc` reported:\n\n```\n{err.strip()}\n```\n\n{ASK}"
            status, _, err = run.run_proc([os.path.join(work, exe)], run.TIMEOUTS["run"], work)
        if status is None:
            return f"The program did not finish within {run.TIMEOUTS['run']} seconds. " + ASK
        err = err.replace(work, "<work>").strip()[-2000:]
        return (f"The program compiled, but stopped with exit status {status} when run. "
                f"It wrote to standard error:\n\n```\n{err}\n```\n\n{ASK}")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def chat(args, messages, seed):
    body = {"model": args.model, "messages": messages, "temperature": args.temperature,
            "seed": seed, "max_tokens": args.max_tokens}
    if args.reasoning_effort:
        body["reasoning_effort"] = args.reasoning_effort
    req = urllib.request.Request(args.api.rstrip("/") + "/chat/completions", data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=args.request_timeout) as r:
        return json.load(r)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--from", dest="source", required=True, help="pilot results, relative to this directory")
    ap.add_argument("--api", default="http://localhost:11434/v1")
    ap.add_argument("--model", required=True)
    ap.add_argument("--context", type=int, required=True)
    ap.add_argument("--max-tokens", type=int, default=4096)
    ap.add_argument("--reasoning-effort", default="")
    ap.add_argument("--temperature", type=float, default=0.7)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--tasks", default="", help="comma-separated task ids (default: all)")
    ap.add_argument("--request-timeout", type=int, default=1800)
    ap.add_argument("--tamp", default=os.path.join(run.ROOT, "target", "release", "tamp" + run.EXE))
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    # The conversation grows by the guide, the replies and the reports.
    if args.max_tokens + 3000 > args.context:
        ap.error(f"--context {args.context} leaves no room for the conversation (up to about 3,000 tokens) and --max-tokens {args.max_tokens}")

    with open(os.path.join(HERE, "tasks.json"), encoding="utf-8") as f:
        tasks = {t["id"]: t for t in json.load(f)}
    with open(os.path.join(HERE, args.source), encoding="utf-8") as f:
        starts = [r for r in map(json.loads, f)
                  if r["model"] == args.model and r["lang"] in ("tamp", "rust") and r["outcome"] in FAILED
                  and (not args.tasks or r["task"] in args.tasks.split(","))]
    expected = {}
    for task in sorted({r["task"] for r in starts}):
        status, out, err = run.run_proc([sys.executable, "-I", os.path.join(HERE, "references", task + ".py")], 120, HERE)
        assert status == 0, (task, err)
        expected[task] = run.normalize(out)

    chains = [(r, fmt) for r in starts for fmt in (("human", "json") if r["lang"] == "tamp" else ("human",))]
    out_path = os.path.join(HERE, args.out)
    done = set()
    if os.path.exists(out_path):
        with open(out_path, encoding="utf-8") as f:
            for line in f:
                c = json.loads(line)
                if c["final"] != "api_error":
                    done.add((c["model"], c["lang"], c["format"], c["task"], c["sample"]))

    with open(out_path, "a", encoding="utf-8", newline="\n") as log:
        for n, (start, fmt) in enumerate(chains, 1):
            key = (args.model, start["lang"], fmt, start["task"], start["sample"])
            if key in done:
                continue
            lang, task = start["lang"], tasks[start["task"]]
            code = run.extract_code(start["reply"])
            # Scored again, so that the report below is about this outcome.
            outcome, details = run.evaluate(lang, code, expected[task["id"]], args.tamp)
            chain = {"model": args.model, "lang": lang, "format": fmt, "task": task["id"], "sample": start["sample"],
                     "context": args.context, "max_tokens": args.max_tokens, "start": outcome,
                     "start_details": details, "rounds": [], "final": outcome, "fixed_round": None}
            if args.reasoning_effort:
                chain["reasoning_effort"] = args.reasoning_effort
            messages = [{"role": "system", "content": run.system_prompt(lang)},
                        {"role": "user", "content": run.user_prompt(task, lang)},
                        {"role": "assistant", "content": start["reply"]}]
            for rnd in range(1, args.rounds + 1):
                if outcome not in FAILED and outcome != "no_code":
                    break
                feedback = report(lang, fmt, code, outcome, args.tamp)
                messages.append({"role": "user", "content": feedback})
                t0 = time.time()
                try:
                    resp = chat(args, messages, seed=start["sample"] * 100 + rnd)
                except (urllib.error.URLError, TimeoutError, OSError) as e:
                    body = e.read().decode("utf-8", "replace")[:300] if isinstance(e, urllib.error.HTTPError) else str(e)[:300]
                    if "repeat limit" in body:
                        chain["rounds"].append({"feedback": feedback, "outcome": "no_code", "details": {"error": body},
                                                "seconds": round(time.time() - t0, 1)})
                        outcome = "no_code"
                        messages.append({"role": "assistant", "content": ""})
                        code = None
                        continue
                    outcome = "api_error"
                    chain["rounds"].append({"feedback": feedback, "outcome": outcome, "details": {"error": body}})
                    break
                msg = resp["choices"][0]["message"]
                reply = msg.get("content") or ""
                usage = resp.get("usage") or {}
                messages.append({"role": "assistant", "content": reply})
                code = run.extract_code(reply)
                if usage.get("total_tokens", 0) > args.context:
                    outcome, details = "context_overflow", {"tokens": usage["total_tokens"]}
                elif code is None:
                    outcome, details = "no_code", {}
                else:
                    outcome, details = run.evaluate(lang, code, expected[task["id"]], args.tamp)
                chain["rounds"].append({"feedback": feedback, "reply": reply, "outcome": outcome, "details": details,
                                        "usage": usage, "finish_reason": resp["choices"][0].get("finish_reason"),
                                        "seconds": round(time.time() - t0, 1)})
                if outcome == "correct":
                    chain["fixed_round"] = rnd
                if outcome == "context_overflow":
                    break
            chain["final"] = outcome
            log.write(json.dumps(chain, ensure_ascii=False) + "\n")
            log.flush()
            steps = " -> ".join([chain["start"]] + [r["outcome"] for r in chain["rounds"]])
            print(f"[{n}/{len(chains)}] {args.model} {lang}/{fmt} {task['id']} #{start['sample']}: {steps}", flush=True)


if __name__ == "__main__":
    main()
