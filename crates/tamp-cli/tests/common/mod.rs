//! Helpers shared by the CLI integration tests.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Result of one `tamp` invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn tamp(args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_tamp"))
        .args(args)
        .output()
        .expect("spawn tamp");
    Run {
        status: out.status.code().expect("tamp exited with a status"),
        stdout: String::from_utf8(out.stdout).expect("utf-8 stdout"),
        stderr: String::from_utf8(out.stderr).expect("utf-8 stderr"),
    }
}

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Lists the `.tamp` files of a directory under tests/programs, sorted.
pub fn programs(kind: &str) -> Vec<PathBuf> {
    programs_in(&format!("tests/programs/{kind}"))
}

/// Programs with recorded expectations: tests/programs/run and examples.
pub fn runnable() -> Vec<PathBuf> {
    let mut v = programs("run");
    v.extend(programs_in("examples"));
    v
}

fn programs_in(rel: &str) -> Vec<PathBuf> {
    let dir = repo_root().join(rel);
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "tamp"))
        .collect();
    v.sort();
    assert!(!v.is_empty(), "no programs in {}", dir.display());
    v
}

/// Values of `// <key>: <value>` header lines, in order.
pub fn directives(source: &str, key: &str) -> Vec<String> {
    let prefix = format!("// {key}:");
    source
        .lines()
        .filter_map(|l| l.strip_prefix(&prefix))
        .map(|v| v.strip_prefix(' ').unwrap_or(v).to_string())
        .collect()
}

/// A fresh directory for test outputs, inside Cargo's per-target temp dir.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}
