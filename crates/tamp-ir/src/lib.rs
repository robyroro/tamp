//! Tamp intermediate representation.
//!
//! * [`ir`]: data structures and their invariants.
//! * [`lower`]: HIR to IR.
//! * [`verify`]: invariant checker.
//! * [`print`]: deterministic text form.
//! * [`interp`]: reference interpreter defining observable behaviour.

pub mod float;
pub mod inline;
pub mod interp;
pub mod ir;
pub mod loops;
pub mod lower;
pub mod print;
pub mod ranges;
pub mod tailcalls;
pub mod verify;

pub use ir::Module;
pub use lower::lower_program;

#[cfg(test)]
mod tests {
    use super::interp::{InterpError, Limits, Outcome, run};
    use super::ir::TrapKind;
    use super::*;

    fn compile(src: &str) -> Module {
        let (p, d) = tamp_syntax::parse_source(src);
        assert!(d.is_empty(), "{d:#?}");
        let (h, d) = tamp_sema::check_program(&p, tamp_sema::Options { require_main: true });
        assert!(d.is_empty(), "{d:#?}");
        let m = lower_program(&h);
        if let Err(e) = verify::verify_module(&m) {
            panic!(
                "verification failed:\n{}\n{}",
                e.join("\n"),
                print::print_module(&m)
            );
        }
        m
    }

    fn exec(src: &str) -> (String, Outcome) {
        let m = compile(src);
        let mut out = Vec::new();
        let o = run(&m, Limits::default(), &mut out).expect("within limits");
        (String::from_utf8(out).unwrap(), o)
    }

    fn stdout(src: &str) -> String {
        let (s, o) = exec(src);
        assert_eq!(o, Outcome::Exit(0));
        s
    }

    fn trap(src: &str) -> TrapKind {
        match exec(src).1 {
            Outcome::Trap(t) => t,
            o => panic!("expected trap, got {o:?}"),
        }
    }

    #[test]
    fn arithmetic_and_calls() {
        assert_eq!(
            stdout("fn fib(n:i64)->i64{if n<2{n}else{fib(n-1)+fib(n-2)}}fn main(){print(fib(20));}"),
            "6765\n"
        );
        assert_eq!(
            stdout(
                "fn gcd(a:i64,b:i64)->i64{var x=a;var y=b;while y!=0{let t=x%y;x=y;y=t;}x}fn main(){print(gcd(1071,462));}"
            ),
            "21\n"
        );
        assert_eq!(
            stdout("fn main(){print(-7/2);print(-7%2);print(7%-2);}"),
            "-3\n-1\n1\n"
        );
    }

    #[test]
    fn control_flow() {
        assert_eq!(
            stdout("fn main(){var s=0;for i in 0..10{if i==2{continue;}if i==6{break;}s=s+i;}print(s);}"),
            "13\n"
        );
        assert_eq!(
            stdout("fn f(x:i64)->bool{print(x);x>0}fn main(){print(f(0)&&f(1));print(f(2)||f(3));}"),
            "0\nfalse\n2\ntrue\n"
        );
        assert_eq!(stdout("fn main(){for i in 5..3{print(i);}print(1);}"), "1\n");
        assert_eq!(stdout("fn f()->i64{return 4;}fn main(){print(f());}"), "4\n");
    }

    #[test]
    fn exit_status() {
        assert_eq!(exec("fn main()->i32{7}").1, Outcome::Exit(7));
    }

    #[test]
    fn integer_traps() {
        assert_eq!(
            trap("fn main(){let x=9223372036854775807;print(x+1);}"),
            TrapKind::IntegerOverflow
        );
        assert_eq!(
            trap("fn main(){let x=u8(0);print(x-1);}"),
            TrapKind::IntegerOverflow
        );
        assert_eq!(
            trap("fn main(){let x=i8(-128);print(-x);}"),
            TrapKind::IntegerOverflow
        );
        assert_eq!(trap("fn main(){let x=0;print(1/x);}"), TrapKind::DivisionByZero);
        assert_eq!(
            trap("fn main(){let x=-1;print(-9223372036854775808/x);}"),
            TrapKind::IntegerOverflow
        );
        assert_eq!(
            trap("fn main(){let x=-1;print(-9223372036854775808%x);}"),
            TrapKind::IntegerOverflow
        );
        assert_eq!(
            trap("fn main(){let x=64;print(1<<x);}"),
            TrapKind::ShiftOutOfRange
        );
        assert_eq!(
            trap("fn main(){let x=-1;print(1>>x);}"),
            TrapKind::ShiftOutOfRange
        );
        assert_eq!(
            trap("fn main(){let x=300;print(u8(x));}"),
            TrapKind::ConversionOutOfRange
        );
        assert_eq!(
            trap("fn main(){let x=1.0e20;print(i64(x));}"),
            TrapKind::ConversionOutOfRange
        );
        assert_eq!(
            trap("fn main(){let a=[1,2,3];let i=3;print(a[i]);}"),
            TrapKind::IndexOutOfBounds
        );
        assert_eq!(
            trap("fn main(){var a=[1,2,3];let i=-1;a[i]=0;}"),
            TrapKind::IndexOutOfBounds
        );
    }

    #[test]
    fn wrapping_and_bits() {
        assert_eq!(stdout("fn main(){let x=u8(250);print(x+%10);}"), "4\n");
        assert_eq!(stdout("fn main(){let x=i8(127);print(x+%1);}"), "-128\n");
        assert_eq!(
            stdout("fn main(){let x=u64(18446744073709551615);print(x*%x);}"),
            "1\n"
        );
        assert_eq!(
            stdout("fn main(){let x=i32(-8);print(x>>1);print(u32(8)>>1);}"),
            "-4\n4\n"
        );
        assert_eq!(
            stdout("fn main(){print(!u8(5));print(!i8(5));print(1<<63);}"),
            "250\n-6\n-9223372036854775808\n"
        );
    }

    #[test]
    fn conversions() {
        assert_eq!(
            stdout("fn main(){print(i64(2.9));print(i64(-2.9));print(u8(255.9));}"),
            "2\n-2\n255\n"
        );
        assert_eq!(
            stdout("fn main(){let x=i64(f32(16777217));print(x);}"),
            "16777216\n"
        );
        assert_eq!(
            stdout("fn main(){print(i64(u8(200)));print(i8(i64(-5)));}"),
            "200\n-5\n"
        );
        assert_eq!(
            trap("fn main(){let n=0.0/0.0;print(i32(n));}"),
            TrapKind::ConversionOutOfRange
        );
    }

    #[test]
    fn arrays_have_value_semantics() {
        assert_eq!(
            stdout(
                "fn sum(a:[i64;4])->i64{var s=0;for i in 0..4{s=s+a[i];}s}fn main(){var a=[1,2,3,4];let b=a;a[0]=100;print(sum(a));print(sum(b));}"
            ),
            "109\n10\n"
        );
        assert_eq!(
            stdout("fn main(){var a=[1,2];a=[a[1],a[0]];print(a[0]);print(a[1]);}"),
            "2\n1\n"
        );
        assert_eq!(
            stdout("fn main(){let a=[7;3];print(a[2]);print([4,5,6][1]);}"),
            "7\n5\n"
        );
        assert_eq!(
            stdout("fn main(){let c=true;let a=if c{[1,2]}else{[3,4]};print(a[1]);}"),
            "2\n"
        );
    }

    #[test]
    fn floats() {
        assert_eq!(
            stdout(
                "fn main(){let x=0.1+0.2;print(x==0.3);print(x>0.3);let n=0.0/0.0;print(n==n);print(n!=n);}"
            ),
            "false\ntrue\nfalse\ntrue\n"
        );
    }

    #[test]
    fn limits_are_enforced() {
        let m = compile("fn main(){while true{}}");
        let r = run(
            &m,
            Limits {
                fuel: 1000,
                ..Limits::default()
            },
            &mut Vec::new(),
        );
        assert!(matches!(r, Err(InterpError::FuelExhausted)));
        let m = compile("fn f(n:i64)->i64{f(n+1)}fn main(){print(f(0));}");
        let r = run(
            &m,
            Limits {
                max_call_depth: 1000,
                ..Limits::default()
            },
            &mut Vec::new(),
        );
        assert!(matches!(r, Err(InterpError::CallDepthExceeded)));
        // A recursive function with a 64 KiB array would need gigabytes at
        // the default call depth; the memory budget stops it first.
        let m = compile("fn f(n:i64)->i64{let a=[n;8192];f(a[0]+1)}fn main(){print(f(0));}");
        let r = run(&m, Limits::default(), &mut Vec::new());
        assert!(matches!(r, Err(InterpError::MemoryLimitExceeded)));
        let r = run(
            &m,
            Limits {
                max_memory: 1024,
                ..Limits::default()
            },
            &mut Vec::new(),
        );
        assert!(matches!(r, Err(InterpError::MemoryLimitExceeded)));
    }

    #[test]
    fn ir_text_is_stable() {
        let m = compile("fn main(){let x=1;print(x+2);}");
        assert_eq!(
            print::print_module(&m),
            "fn main() {\n  locals l0:i64\nb0:\n  t0 = const.i64 1\n  store l0 t0\n  t1 = load l0\n  t2 = const.i64 2\n  t3 = add.i64 t1 t2\n  print.i64 t3\n  ret\n}\n"
        );
    }

    #[test]
    fn verifier_rejects_broken_ir() {
        let mut m = compile("fn main(){let x=1;print(x+2);}");
        // Use a temporary before its definition.
        m.funcs[0].blocks[0].insts.swap(2, 4);
        assert!(verify::verify_module(&m).is_err());
        let mut m = compile("fn main(){let x=1;print(x);}");
        m.funcs[0].blocks[0].term = ir::Terminator::Jump(ir::BlockId(9));
        assert!(verify::verify_module(&m).is_err());
    }
}
