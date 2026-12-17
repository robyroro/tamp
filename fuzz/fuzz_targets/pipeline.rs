//! The front end and IR passes on arbitrary input.
//!
//! For any UTF-8 input that parses: type checking does not panic and its
//! diagnostics are well formed. For a program that also checks: lowering
//! produces IR that verifies, before and after the optimizing passes, and
//! the interpreter gives the same output and outcome on the IR as lowered
//! and on the optimized IR with range proofs. A proof that fails at run
//! time (`ProofViolated`) is a failure. Runs that end at an interpreter
//! limit are not compared: the passes change how much fuel, call depth and
//! memory a program uses.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tamp_diagnostics::{Diagnostic, LineIndex, render_human, render_json};
use tamp_ir::interp::{InterpError, Limits, Outcome};

fn check_diagnostics(src: &str, diags: &[Diagnostic]) {
    let index = LineIndex::new(src);
    for d in diags {
        if let Some(s) = d.span {
            let (a, b) = (s.start as usize, s.end as usize);
            assert!(a <= b && b <= src.len() && src.is_char_boundary(a) && src.is_char_boundary(b));
        }
        render_human(d, "fuzz.tamp", Some(src));
        render_json(d, "fuzz.tamp", Some(&index));
    }
}

fn verify(m: &tamp_ir::Module, stage: &str) {
    if let Err(errs) = tamp_ir::verify::verify_module(m) {
        panic!(
            "invalid IR {stage}:\n{errs:#?}\n{}",
            tamp_ir::print::print_module(m)
        );
    }
}

/// Runs `m` with small limits. `None` if it stopped at a limit.
fn run(m: &tamp_ir::Module) -> Option<(Vec<u8>, Outcome)> {
    let limits = Limits {
        fuel: 200_000,
        max_call_depth: 64,
        max_memory: 1 << 22,
    };
    let mut out = Vec::new();
    match tamp_ir::interp::run(m, limits, &mut out) {
        Ok(o) => Some((out, o)),
        Err(InterpError::FuelExhausted | InterpError::CallDepthExceeded | InterpError::MemoryLimitExceeded) => None,
        Err(e) => panic!("interpreter error: {e:?}"),
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let (ast, d) = tamp_syntax::parse_source(src);
    if d.iter().any(Diagnostic::is_error) {
        return;
    }
    let (hir, d) = tamp_sema::check_program(&ast, tamp_sema::Options { require_main: true });
    check_diagnostics(src, &d);
    if d.iter().any(Diagnostic::is_error) {
        return;
    }

    let lowered = tamp_ir::lower_program(&hir);
    verify(&lowered, "after lowering");
    let mut opt = lowered.clone();
    tamp_ir::inline::inline_calls(&mut opt);
    verify(&opt, "after inlining");
    tamp_ir::tailcalls::loop_tail_calls(&mut opt);
    verify(&opt, "after tail calls");
    tamp_ir::loops::rotate_loops(&mut opt);
    verify(&opt, "after loop rotation");
    tamp_ir::ranges::prove_checks(&mut opt);
    verify(&opt, "after range analysis");

    if let (Some(a), Some(b)) = (run(&lowered), run(&opt)) {
        assert!(
            a == b,
            "optimized IR disagrees: {:?} {:?} against {:?} {:?}",
            String::from_utf8_lossy(&b.0),
            b.1,
            String::from_utf8_lossy(&a.0),
            a.1
        );
    }
});
