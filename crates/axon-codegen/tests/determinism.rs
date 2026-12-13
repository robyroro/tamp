//! The backend must produce byte-identical objects for identical input.

use axon_codegen::{OptLevel, compile_object};

fn module(src: &str) -> axon_ir::Module {
    let (ast, d) = axon_syntax::parse_source(src);
    assert!(d.is_empty(), "{d:?}");
    let (hir, d) = axon_sema::check_program(&ast, axon_sema::Options { require_main: true });
    assert!(d.is_empty(), "{d:?}");
    axon_ir::lower_program(&hir)
}

#[test]
fn objects_are_byte_identical_across_runs() {
    let src = "fn f(a:[i64;4],i:i64)->i64{a[i]/(i-1)}fn main()->i32{var a=[1,2,3,4];a[0]=f(a,2)<<1;print(a[0]);print(u8(a[1]));i32(a[3])}";
    for opt in [OptLevel::None, OptLevel::Speed] {
        let a = compile_object(&module(src), opt).expect("compiles");
        let b = compile_object(&module(src), opt).expect("compiles");
        assert!(
            a == b,
            "object output differs between two compilations at {opt:?}"
        );
    }
}
