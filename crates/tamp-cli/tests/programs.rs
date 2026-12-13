//! Golden-program tests: every program under tests/programs/run and
//! examples/ is executed by the reference interpreter and as a native
//! executable, and both must produce the stdout, stderr and exit status
//! recorded in its header.
//! Every program under tests/programs/reject must fail with exactly the
//! error codes recorded in its header.

mod common;

use common::{directives, programs, runnable, tamp};
use std::collections::BTreeSet;

fn expected(source: &str) -> (String, String, i32) {
    let stdout: String = directives(source, "stdout")
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let stderr: String = directives(source, "stderr")
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let exit = directives(source, "exit")
        .first()
        .map(|s| s.parse().expect("numeric exit directive"))
        .unwrap_or(0);
    (stdout, stderr, exit)
}

#[test]
fn run_programs_match_expectations_in_both_engines() {
    let mut failures = Vec::new();
    for path in runnable() {
        let source = std::fs::read_to_string(&path).unwrap();
        let (stdout, stderr, exit) = expected(&source);
        let p = path.to_str().unwrap();
        for engine in ["interp", "run"] {
            let r = tamp(&[engine, p]);
            if r.stdout != stdout || r.stderr != stderr || r.status != exit {
                failures.push(format!(
                    "{p} [{engine}]\n  expected status {exit}, stdout {stdout:?}, stderr {stderr:?}\n  actual   status {}, stdout {:?}, stderr {:?}",
                    r.status, r.stdout, r.stderr
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn run_programs_are_unchanged_by_optimization_level() {
    for path in runnable() {
        let p = path.to_str().unwrap();
        assert_eq!(tamp(&["run", p]), tamp(&["run", "-O0", p]), "{p}");
    }
}

fn error_codes(stderr: &str) -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    for line in stderr.lines() {
        let v: serde_json::Value = serde_json::from_str(line).expect("each stderr line is JSON");
        if v["schema"] == "tamp.diagnostic" && v["severity"] == "error" {
            codes.insert(v["code"].as_str().unwrap().to_string());
        }
    }
    codes
}

#[test]
fn reject_programs_report_exactly_the_expected_codes() {
    let mut failures = Vec::new();
    for path in programs("reject") {
        let source = std::fs::read_to_string(&path).unwrap();
        let want: BTreeSet<String> = directives(&source, "error").into_iter().collect();
        assert!(!want.is_empty(), "{} has no error directive", path.display());
        let command = directives(&source, "command")
            .first()
            .cloned()
            .unwrap_or_else(|| "check".into());
        let p = path.to_str().unwrap();
        let r = tamp(&[&command, "--diagnostics=json", p]);
        let got = error_codes(&r.stderr);
        if r.status != 1 || got != want || !r.stdout.is_empty() {
            failures.push(format!(
                "{p}: expected {want:?} with status 1, got {got:?} with status {}\n{}",
                r.status, r.stderr
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Checks the documented shape of every JSON line for the reject corpus.
#[test]
fn json_diagnostics_follow_schema_version_1() {
    for path in programs("reject") {
        let p = path.to_str().unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        let r = tamp(&["check", "--diagnostics=json", p]);
        let lines: Vec<&str> = r.stderr.lines().collect();
        let (summary, diags) = lines.split_last().expect("at least the summary line");
        let s: serde_json::Value = serde_json::from_str(summary).unwrap();
        assert_eq!(s["schema"], "tamp.summary", "{p}");
        assert_eq!(s["version"], 1);
        assert_eq!(s["command"], "check");
        assert_eq!(s["errors"].as_u64().unwrap() as usize, diags.len(), "{p}");
        for line in diags {
            let d: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(d["schema"], "tamp.diagnostic");
            assert_eq!(d["version"], 1);
            let code = d["code"].as_str().unwrap();
            assert!(
                code.len() == 10
                    && code.starts_with("TAMP-E")
                    && code[6..].bytes().all(|b| b.is_ascii_digit()),
                "{code}"
            );
            assert!(["error", "warning", "note"].contains(&d["severity"].as_str().unwrap()));
            assert!(d["phase"].is_string() && d["message"].is_string());
            assert_eq!(d["file"].as_str().unwrap(), p);
            assert!(d["notes"].is_array() && d["suggestions"].is_array());
            if !d["span"].is_null() {
                let sp = &d["span"];
                let (start, end) = (sp["start"].as_u64().unwrap(), sp["end"].as_u64().unwrap());
                assert!(
                    start <= end && end as usize <= source.len(),
                    "{p}: span out of range"
                );
                assert!(sp["line"].as_u64().unwrap() >= 1 && sp["column"].as_u64().unwrap() >= 1);
            }
            for sug in d["suggestions"].as_array().unwrap() {
                assert!(sug["message"].is_string());
                for e in sug["edits"].as_array().unwrap() {
                    let (start, end) = (e["start"].as_u64().unwrap(), e["end"].as_u64().unwrap());
                    assert!(start <= end && end as usize <= source.len());
                    assert!(e["text"].is_string());
                }
            }
        }
    }
}

/// Applying any single suggestion must remove at least one occurrence of
/// the diagnostic it was attached to. This does not prove a suggestion is
/// what the author meant; it checks that suggestions are well-formed edits
/// that address the reported problem.
#[test]
fn suggestions_address_their_diagnostic() {
    let dir = common::temp_dir("suggestions");
    let mut checked = 0;
    for path in programs("reject") {
        let p = path.to_str().unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        let r = tamp(&["check", "--diagnostics=json", p]);
        let count = |stderr: &str, code: &str| {
            stderr
                .lines()
                .filter(|l| l.contains(&format!("\"code\":\"{code}\"")))
                .count()
        };
        for line in r.stderr.lines() {
            let d: serde_json::Value = serde_json::from_str(line).unwrap();
            let Some(sugs) = d["suggestions"].as_array() else {
                continue;
            };
            let code = d["code"].as_str().unwrap();
            for (i, sug) in sugs.iter().enumerate() {
                let mut edits: Vec<(usize, usize, String)> = sug["edits"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|e| {
                        (
                            e["start"].as_u64().unwrap() as usize,
                            e["end"].as_u64().unwrap() as usize,
                            e["text"].as_str().unwrap().to_string(),
                        )
                    })
                    .collect();
                edits.sort_by_key(|e| std::cmp::Reverse(e.0));
                let mut fixed = source.clone();
                for (s, e, t) in edits {
                    fixed.replace_range(s..e, &t);
                }
                let out = dir.join(format!(
                    "{}-{i}.tamp",
                    path.file_stem().unwrap().to_str().unwrap()
                ));
                std::fs::write(&out, &fixed).unwrap();
                let r2 = tamp(&["check", "--diagnostics=json", out.to_str().unwrap()]);
                assert!(
                    count(&r2.stderr, code) < count(&r.stderr, code),
                    "{p}: suggestion {i} for {code} did not remove it:\n{fixed}\n{}",
                    r2.stderr
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "the reject corpus has no suggestions to check");
}

#[test]
fn formatter_output_is_a_fixpoint_and_checks() {
    let dir = common::temp_dir("fmt");
    for path in runnable() {
        let p = path.to_str().unwrap();
        for style in [None, Some("--pretty")] {
            let mut args = vec!["fmt", "--drop-comments", p];
            args.extend(style);
            let once = tamp(&args);
            assert_eq!(once.status, 0, "{p}: {}", once.stderr);
            let f = dir.join(path.file_name().unwrap());
            std::fs::write(&f, &once.stdout).unwrap();
            let fp = f.to_str().unwrap();
            let mut args2 = vec!["fmt", fp];
            args2.extend(style);
            assert_eq!(tamp(&args2).stdout, once.stdout, "{p}: fmt is not idempotent");
            // Formatting preserves behaviour.
            assert_eq!(tamp(&["interp", fp]), tamp(&["interp", p]), "{p}");
        }
    }
}
