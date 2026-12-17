//! Command-line behaviour: usage errors, exit codes and limits.

mod common;

use common::{tamp, temp_dir};

fn write(name: &str, source: &str) -> String {
    let dir = temp_dir(&format!("cli-{name}"));
    let p = dir.join(format!("{name}.tamp"));
    std::fs::write(&p, source).unwrap();
    p.to_str().unwrap().to_string()
}

#[test]
fn version_and_help() {
    let v = tamp(&["--version"]);
    assert_eq!(v.status, 0);
    assert_eq!(v.stdout, format!("tamp {}\n", env!("CARGO_PKG_VERSION")));
    assert!(tamp(&["--help"]).stdout.contains("usage: tamp"));
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(tamp(&["frobnicate", "x.tamp"]).status, 2);
    assert_eq!(tamp(&["check"]).status, 2);
    assert_eq!(tamp(&["check", "--bogus", "x.tamp"]).status, 2);
    assert_eq!(tamp(&["check", "does-not-exist.tamp"]).status, 2);
}

#[test]
fn check_succeeds_silently_and_emits_summary_in_json() {
    let p = write("ok", "fn f()->i64{1}");
    let r = tamp(&["check", &p]);
    assert_eq!((r.status, r.stdout.as_str(), r.stderr.as_str()), (0, "", ""));
    let r = tamp(&["check", "--diagnostics=json", &p]);
    assert_eq!(r.status, 0);
    let s: serde_json::Value = serde_json::from_str(r.stderr.trim()).unwrap();
    assert_eq!(s["schema"], "tamp.summary");
    assert_eq!(s["status"], "ok");
    assert_eq!(s["errors"], 0);
}

#[test]
fn non_utf8_source_is_rejected() {
    let dir = temp_dir("cli-utf8");
    let p = dir.join("bad.tamp");
    std::fs::write(&p, b"fn f(){}\xff").unwrap();
    let r = tamp(&["check", "--diagnostics=json", p.to_str().unwrap()]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("\"code\":\"TAMP-E0002\""), "{}", r.stderr);
}

#[test]
fn interpreter_limits_exit_4() {
    let p = write("spin", "fn main(){while true{}}");
    let r = tamp(&["interp", "--fuel", "10000", "--diagnostics=json", &p]);
    assert_eq!(r.status, 4);
    assert!(r.stderr.contains("TAMP-E0801"), "{}", r.stderr);

    // Not tail calls (`+1` after them): a call to itself as a function's
    // last action becomes a loop and would run until `n` overflows.
    let p = write("depth", "fn f(n:i64)->i64{f(n+1)+1}fn main(){print(f(0));}");
    let r = tamp(&["interp", "--max-call-depth", "50", "--diagnostics=json", &p]);
    assert_eq!(r.status, 4);
    assert!(r.stderr.contains("TAMP-E0802"), "{}", r.stderr);

    let p = write(
        "big",
        "fn f(n:i64)->i64{let a=[n;8192];f(a[0]+1)+1}fn main(){print(f(0));}",
    );
    let r = tamp(&["interp", "--max-memory", "100000000", "--diagnostics=json", &p]);
    assert_eq!(r.status, 4);
    assert!(r.stderr.contains("TAMP-E0803"), "{}", r.stderr);
}

#[test]
fn emit_ir_is_deterministic() {
    let p = write("ir", "fn main(){let x=1;print(x+2);}");
    let a = tamp(&["emit-ir", &p]);
    assert_eq!(a.status, 0);
    assert_eq!(a, tamp(&["emit-ir", &p]));
    // `x` is known to be 1, so range analysis proves `x+2` cannot overflow.
    assert!(a.stdout.contains("add.proven.i64"), "{}", a.stdout);
}

#[test]
fn build_writes_an_executable() {
    let dir = temp_dir("cli-build");
    let src = dir.join("hello.tamp");
    std::fs::write(&src, "fn main()->i32{print(7);3}").unwrap();
    let exe = dir.join(if cfg!(windows) { "out.exe" } else { "out" });
    let r = tamp(&["build", src.to_str().unwrap(), "-o", exe.to_str().unwrap()]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    // Executing a program this test just compiled from a fixed source.
    let out = std::process::Command::new(&exe).output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "7\n");
}

#[test]
fn fmt_refuses_to_drop_comments_silently() {
    let p = write("comments", "// keep me\nfn f(){}");
    assert_eq!(tamp(&["fmt", &p]).status, 2);
    let r = tamp(&["fmt", "--drop-comments", &p]);
    assert_eq!((r.status, r.stdout.as_str()), (0, "fn f(){}\n"));
}

#[test]
fn errors_in_several_functions_are_all_reported() {
    let p = write("multi", "fn a()->i64{x}fn b()->bool{1}fn c(){let y=1;y=2;}");
    let r = tamp(&["check", "--diagnostics=json", &p]);
    assert_eq!(r.status, 1);
    for code in ["TAMP-E0301", "TAMP-E0401", "TAMP-E0405"] {
        assert!(r.stderr.contains(code), "missing {code}:\n{}", r.stderr);
    }
}

/// Native code traps with `stack_overflow` instead of crashing when the
/// stack budget runs out; the interpreter reports its call-depth limit.
#[test]
fn stack_exhaustion_is_a_trap_in_native_code() {
    let deep = write(
        "deep",
        "fn f(n:i64)->i64{if n==0{0}else{f(n-1)+1}}fn main(){print(f(100000000));}",
    );
    for opt in [None, Some("-O0")] {
        let mut args = vec!["run"];
        args.extend(opt);
        args.push(&deep);
        let r = tamp(&args);
        assert_eq!(
            (r.status, r.stderr.as_str()),
            (101, "tamp: trap: stack_overflow\n"),
            "{opt:?}"
        );
    }
    assert_eq!(tamp(&["interp", &deep]).status, 4);

    // A frame larger than the whole budget traps before it is allocated.
    let arrays: String = (0..70).map(|i| format!("let a{i}=[1;8192];")).collect();
    let huge = write(
        "huge",
        &format!("fn g()->i64{{{arrays}a0[0]+a69[1]}}fn main(){{print(1);print(g());}}"),
    );
    let r = tamp(&["run", &huge]);
    assert_eq!(
        (r.status, r.stdout.as_str(), r.stderr.as_str()),
        (101, "1\n", "tamp: trap: stack_overflow\n")
    );

    // Calls with no branch between them are checked together, for the
    // largest frame, before the first: `s()` and `print(a)` never run
    // (at -O0, where `s` is not inlined).
    let grouped = write(
        "grouped",
        &format!(
            "fn s()->i64{{1}}fn g()->i64{{{arrays}a0[0]+a69[1]}}fn main(){{print(1);let a=s();print(a);print(g());}}"
        ),
    );
    let r = tamp(&["run", "-O0", &grouped]);
    assert_eq!(
        (r.status, r.stdout.as_str(), r.stderr.as_str()),
        (101, "1\n", "tamp: trap: stack_overflow\n")
    );

    // A call to itself as a function's last action reuses its frame, with
    // optimizations only.
    let tail = write(
        "tail",
        "fn d(n:i64,acc:i64)->i64{if n==0{acc}else{d(n-1,acc+1)}}fn main(){print(d(10000000,0));}",
    );
    let r = tamp(&["run", &tail]);
    assert_eq!((r.status, r.stdout.as_str()), (0, "10000000\n"));
    let r = tamp(&["run", "-O0", &tail]);
    assert_eq!(
        (r.status, r.stderr.as_str()),
        (101, "tamp: trap: stack_overflow\n")
    );

    // Moderate recursion is unaffected.
    let ok = write(
        "moderate",
        "fn f(n:i64)->i64{if n==0{0}else{f(n-1)+1}}fn main(){print(f(20000));}",
    );
    for engine in ["run", "interp"] {
        let r = tamp(&[engine, &ok]);
        assert_eq!((r.status, r.stdout.as_str()), (0, "20000\n"), "{engine}");
    }
}
