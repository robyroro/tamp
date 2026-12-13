//! Command-line behaviour: usage errors, exit codes and limits.

mod common;

use common::{axon, temp_dir};

fn write(name: &str, source: &str) -> String {
    let dir = temp_dir(&format!("cli-{name}"));
    let p = dir.join(format!("{name}.ax"));
    std::fs::write(&p, source).unwrap();
    p.to_str().unwrap().to_string()
}

#[test]
fn version_and_help() {
    let v = axon(&["--version"]);
    assert_eq!(v.status, 0);
    assert_eq!(v.stdout, format!("axon {}\n", env!("CARGO_PKG_VERSION")));
    assert!(axon(&["--help"]).stdout.contains("usage: axon"));
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(axon(&["frobnicate", "x.ax"]).status, 2);
    assert_eq!(axon(&["check"]).status, 2);
    assert_eq!(axon(&["check", "--bogus", "x.ax"]).status, 2);
    assert_eq!(axon(&["check", "does-not-exist.ax"]).status, 2);
}

#[test]
fn check_succeeds_silently_and_emits_summary_in_json() {
    let p = write("ok", "fn f()->i64{1}");
    let r = axon(&["check", &p]);
    assert_eq!((r.status, r.stdout.as_str(), r.stderr.as_str()), (0, "", ""));
    let r = axon(&["check", "--diagnostics=json", &p]);
    assert_eq!(r.status, 0);
    let s: serde_json::Value = serde_json::from_str(r.stderr.trim()).unwrap();
    assert_eq!(s["schema"], "axon.summary");
    assert_eq!(s["status"], "ok");
    assert_eq!(s["errors"], 0);
}

#[test]
fn non_utf8_source_is_rejected() {
    let dir = temp_dir("cli-utf8");
    let p = dir.join("bad.ax");
    std::fs::write(&p, b"fn f(){}\xff").unwrap();
    let r = axon(&["check", "--diagnostics=json", p.to_str().unwrap()]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("\"code\":\"AXON-E0002\""), "{}", r.stderr);
}

#[test]
fn interpreter_limits_exit_4() {
    let p = write("spin", "fn main(){while true{}}");
    let r = axon(&["interp", "--fuel", "10000", "--diagnostics=json", &p]);
    assert_eq!(r.status, 4);
    assert!(r.stderr.contains("AXON-E0801"), "{}", r.stderr);

    let p = write("deep", "fn f(n:i64)->i64{f(n+1)}fn main(){print(f(0));}");
    let r = axon(&["interp", "--max-call-depth", "50", "--diagnostics=json", &p]);
    assert_eq!(r.status, 4);
    assert!(r.stderr.contains("AXON-E0802"), "{}", r.stderr);

    let p = write(
        "big",
        "fn f(n:i64)->i64{let a=[n;8192];f(a[0]+1)}fn main(){print(f(0));}",
    );
    let r = axon(&["interp", "--max-memory", "100000000", "--diagnostics=json", &p]);
    assert_eq!(r.status, 4);
    assert!(r.stderr.contains("AXON-E0803"), "{}", r.stderr);
}

#[test]
fn emit_ir_is_deterministic() {
    let p = write("ir", "fn main(){let x=1;print(x+2);}");
    let a = axon(&["emit-ir", &p]);
    assert_eq!(a.status, 0);
    assert_eq!(a, axon(&["emit-ir", &p]));
    assert!(a.stdout.contains("add.i64"), "{}", a.stdout);
}

#[test]
fn build_writes_an_executable() {
    let dir = temp_dir("cli-build");
    let src = dir.join("hello.ax");
    std::fs::write(&src, "fn main()->i32{print(7);3}").unwrap();
    let exe = dir.join(if cfg!(windows) { "out.exe" } else { "out" });
    let r = axon(&["build", src.to_str().unwrap(), "-o", exe.to_str().unwrap()]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    // Executing a program this test just compiled from a fixed source.
    let out = std::process::Command::new(&exe).output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "7\n");
}

#[test]
fn fmt_refuses_to_drop_comments_silently() {
    let p = write("comments", "// keep me\nfn f(){}");
    assert_eq!(axon(&["fmt", &p]).status, 2);
    let r = axon(&["fmt", "--drop-comments", &p]);
    assert_eq!((r.status, r.stdout.as_str()), (0, "fn f(){}\n"));
}

#[test]
fn errors_in_several_functions_are_all_reported() {
    let p = write("multi", "fn a()->i64{x}fn b()->bool{1}fn c(){let y=1;y=2;}");
    let r = axon(&["check", "--diagnostics=json", &p]);
    assert_eq!(r.status, 1);
    for code in ["AXON-E0301", "AXON-E0401", "AXON-E0405"] {
        assert!(r.stderr.contains(code), "missing {code}:\n{}", r.stderr);
    }
}
