//! Semantic analysis for Tamp: name resolution and type checking, producing
//! the typed HIR consumed by lowering.

pub mod check;
pub mod hir;
pub mod types;

pub use check::{Options, check_program};

#[cfg(test)]
mod tests {
    use super::*;
    use tamp_diagnostics::{Code, codes};

    fn check(src: &str) -> Vec<Code> {
        let (p, d) = tamp_syntax::parse_source(src);
        assert!(d.is_empty(), "parse errors: {d:#?}");
        let (_, d) = check_program(&p, Options { require_main: false });
        d.into_iter().map(|d| d.code).collect()
    }

    fn ok(src: &str) {
        assert_eq!(check(src), vec![], "{src}");
    }

    #[test]
    fn accepts_corpus_programs() {
        ok("fn add(a:i64,b:i64)->i64{a+b}");
        ok("fn max3(a:i64,b:i64,c:i64)->i64{if a>=b&&a>=c{a}else if b>=c{b}else{c}}");
        ok("fn fib(n:i64)->i64{if n<2{n}else{fib(n-1)+fib(n-2)}}");
        ok("fn fib(n:i64)->i64{var a=0;var b=1;for i in 0..n{let t=a+b;a=b;b=t;}a}");
        ok(
            "fn is_prime(n:i64)->bool{if n<2{return false;}var i=2;while i*i<=n{if n%i==0{return false;}i=i+1;}true}",
        );
        ok("fn array_sum(a:[i64;8])->i64{var s=0;for i in 0..8{s=s+a[i];}s}");
        ok("fn main(){let x=add(1,2);print(x);}fn add(a:i64,b:i64)->i64{a+b}");
    }

    #[test]
    fn literals_take_type_from_context() {
        ok("fn f(x:u8)->u8{x+200}");
        ok("fn f(x:u8)->u8{200+x}");
        ok("fn f()->u8{255}");
        ok("fn f()->i8{-128}");
        ok("fn f()->f32{1.5}");
        ok("fn f()->u64{u64(18446744073709551615)}");
        assert_eq!(check("fn f()->u8{256}"), vec![codes::LITERAL_OUT_OF_RANGE]);
        assert_eq!(check("fn f()->u8{-1}"), vec![codes::LITERAL_OUT_OF_RANGE]);
        assert_eq!(
            check("fn f()->i64{9223372036854775808}"),
            vec![codes::LITERAL_OUT_OF_RANGE]
        );
        assert_eq!(check("fn f()->f64{1}"), vec![codes::TYPE_MISMATCH]);
        assert_eq!(check("fn f()->f32{1.0e39}"), vec![codes::LITERAL_OUT_OF_RANGE]);
        // `if` branches without an expected type: a literal branch takes
        // the type of the other branch, whichever side it is on.
        ok("fn f(c:bool,x:i32){print(if c{0}else{x});}");
        ok("fn f(c:bool,x:i32){print(if c{x}else{0});}");
        ok("fn f(c:bool,x:u8){print(if c{1}else if c{x}else{2});}");
        ok("fn f(c:bool){print(if c{1}else{2});}");
        assert_eq!(
            check("fn f(c:bool,x:u8){print(if c{256}else{x});}"),
            vec![codes::LITERAL_OUT_OF_RANGE]
        );
    }

    #[test]
    fn no_implicit_conversions() {
        assert_eq!(check("fn f(a:i32,b:i64)->i64{a+b}"), vec![codes::TYPE_MISMATCH]);
        assert_eq!(check("fn f(a:i32)->i64{a}"), vec![codes::TYPE_MISMATCH]);
        ok("fn f(a:i32)->i64{i64(a)}");
        ok("fn f(a:f64)->i32{i32(a)}");
        assert_eq!(
            check("fn f(a:bool)->i32{i32(a)}"),
            vec![codes::INVALID_CONVERSION]
        );
    }

    #[test]
    fn operator_typing() {
        assert_eq!(check("fn f(a:bool)->bool{a+a}"), vec![codes::INVALID_OPERAND]);
        assert_eq!(check("fn f(a:f64)->f64{a%a}"), vec![codes::INVALID_OPERAND]);
        assert_eq!(check("fn f(a:u32)->u32{-a}"), vec![codes::INVALID_OPERAND]);
        assert_eq!(check("fn f(a:f64)->f64{a&a}"), vec![codes::INVALID_OPERAND]);
        assert_eq!(check("fn f(a:bool)->bool{a<a}"), vec![codes::INVALID_OPERAND]);
        ok("fn f(a:bool)->bool{a==a}");
        ok("fn f(a:u32)->u32{!a}");
        ok("fn f(a:u32)->u32{0-%a}");
    }

    #[test]
    fn names_and_shadowing() {
        assert_eq!(check("fn f()->i64{x}"), vec![codes::UNKNOWN_NAME]);
        assert_eq!(check("fn f(x:i64)->i64{let x=1;x}"), vec![codes::SHADOWED_NAME]);
        assert_eq!(check("fn f(){let x=1;{let x=2;}}"), vec![codes::SHADOWED_NAME]);
        ok("fn f(){{let x=1;}{let x=2;}}");
        ok("fn f(){for i in 0..3{}for i in 0..3{}}");
        assert_eq!(check("fn f(){let f=1;}"), vec![codes::SHADOWED_NAME]);
        assert_eq!(check("fn i64(){}"), vec![codes::RESERVED_NAME]);
        assert_eq!(check("fn f(){let print=1;}"), vec![codes::RESERVED_NAME]);
        assert_eq!(check("fn f(){} fn f(){}"), vec![codes::DUPLICATE_FUNCTION]);
        assert_eq!(check("fn f(){g();}"), vec![codes::UNKNOWN_FUNCTION]);
    }

    #[test]
    fn mutability() {
        assert_eq!(check("fn f(){let x=1;x=2;}"), vec![codes::ASSIGN_TO_IMMUTABLE]);
        assert_eq!(check("fn f(a:i64){a=2;}"), vec![codes::ASSIGN_TO_IMMUTABLE]);
        assert_eq!(
            check("fn f(){for i in 0..3{i=1;}}"),
            vec![codes::ASSIGN_TO_IMMUTABLE]
        );
        assert_eq!(
            check("fn f(){let a=[1,2];a[0]=3;}"),
            vec![codes::ASSIGN_TO_IMMUTABLE]
        );
        ok("fn f(){var a=[1,2];a[0]=3;}");
    }

    #[test]
    fn statements_and_blocks() {
        assert_eq!(
            check("fn f()->i64{1;}"),
            vec![codes::UNUSED_VALUE, codes::TYPE_MISMATCH]
        );
        assert_eq!(check("fn f(){if true{1}else{2}}"), vec![codes::TYPE_MISMATCH]);
        assert_eq!(
            check("fn f(){if true{1}else{2} print(1);}"),
            vec![codes::NON_UNIT_STATEMENT]
        );
        assert_eq!(
            check("fn f()->i64{if true{1}}"),
            vec![codes::TYPE_MISMATCH, codes::TYPE_MISMATCH]
        );
        ok("fn g()->i64{1} fn f(){g();}");
        ok("fn f()->i64{return 1;}");
        ok("fn f(x:bool)->i64{if x{return 1;}else{2}}");
        assert_eq!(check("fn f(){break;}"), vec![codes::LOOP_CONTROL_OUTSIDE_LOOP]);
        assert_eq!(check("fn f()->i64{return;}"), vec![codes::TYPE_MISMATCH]);
    }

    #[test]
    fn trailing_semicolon_hint() {
        let (p, _) = tamp_syntax::parse_source("fn f()->i64{let x=1;x;}");
        let (_, d) = check_program(&p, Options::default());
        let last = d.last().unwrap();
        assert_eq!(last.code, codes::TYPE_MISMATCH);
        assert_eq!(last.suggestions[0].edits[0].text, "");
    }

    #[test]
    fn arrays() {
        ok("fn f()->i64{let a:[i64;3]=[1,2,3];a[0]+a[2]}");
        ok("fn f()->u8{let a=[u8(0);4];a[3]}");
        assert_eq!(
            check("fn f()->i64{let a=[1,2];a[true]}"),
            vec![codes::TYPE_MISMATCH]
        );
        assert_eq!(check("fn f(){let a=[[1]];}"), vec![codes::INVALID_ARRAY_TYPE]);
        assert_eq!(
            check("fn f(){let a=[0;100000];}"),
            vec![codes::INVALID_ARRAY_TYPE]
        );
        assert_eq!(
            check("fn f()->[i64;2]{[1,2]}"),
            vec![codes::UNSUPPORTED_ARRAY_USE]
        );
        assert_eq!(
            check("fn f(){let a:[i64;2]=[1,2,3];}"),
            vec![codes::TYPE_MISMATCH]
        );
    }

    #[test]
    fn main_signature() {
        let (p, _) = tamp_syntax::parse_source("fn f(){}");
        let (_, d) = check_program(&p, Options { require_main: true });
        assert_eq!(d[0].code, codes::MISSING_MAIN);
        assert_eq!(check("fn main(x:i64){}"), vec![codes::INVALID_MAIN]);
        assert_eq!(check("fn main()->i64{0}"), vec![codes::INVALID_MAIN]);
        ok("fn main()->i32{0}");
    }

    #[test]
    fn print_types() {
        ok("fn f(){print(true);print(u8(3));print(1.5);print(f32(2));}");
        assert_eq!(
            check("fn f(){print([1;2]);}"),
            vec![codes::UNSUPPORTED_PRINT_TYPE]
        );
        assert_eq!(check("fn f(){print(f());}"), vec![codes::UNSUPPORTED_PRINT_TYPE]);
    }
}
