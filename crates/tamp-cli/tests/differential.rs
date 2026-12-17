//! Differential testing: random well-typed programs are run by the reference
//! interpreter and as native executables; stdout, stderr and exit status
//! must agree exactly.
//!
//! Programs are generated from a fixed seed so failures reproduce. Every
//! generated loop has a constant trip count, so every program terminates.
//! Set TAMP_DIFF_CASES to change the number of programs (default 40) and
//! TAMP_DIFF_SEED to change the seed.

mod common;

use common::{tamp, temp_dir};
use std::fmt::Write;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

#[derive(Clone, Copy)]
struct IntTy {
    name: &'static str,
    bits: u32,
    signed: bool,
}

const TYPES: [IntTy; 8] = [
    IntTy {
        name: "i8",
        bits: 8,
        signed: true,
    },
    IntTy {
        name: "i16",
        bits: 16,
        signed: true,
    },
    IntTy {
        name: "i32",
        bits: 32,
        signed: true,
    },
    IntTy {
        name: "i64",
        bits: 64,
        signed: true,
    },
    IntTy {
        name: "u8",
        bits: 8,
        signed: false,
    },
    IntTy {
        name: "u16",
        bits: 16,
        signed: false,
    },
    IntTy {
        name: "u32",
        bits: 32,
        signed: false,
    },
    IntTy {
        name: "u64",
        bits: 64,
        signed: false,
    },
];

impl IntTy {
    fn max(self) -> u128 {
        if self.signed {
            (1u128 << (self.bits - 1)) - 1
        } else {
            (1u128 << self.bits) - 1
        }
    }
}

struct Gen {
    rng: Rng,
    ty: IntTy,
    vars: Vec<String>,
    loop_vars: Vec<String>,
    next_name: usize,
    out: String,
}

impl Gen {
    fn literal(&mut self) -> String {
        let max = self.ty.max();
        let v = match self.rng.below(6) {
            0 => 0,
            1 => 1,
            2 => max,
            3 => max - 1,
            4 => u128::from(self.rng.below(16)),
            _ => u128::from(self.rng.next()) % (max + 1),
        };
        v.to_string()
    }

    fn leaf(&mut self) -> String {
        match self.rng.below(10) {
            0..=4 if !self.vars.is_empty() => {
                let i = self.rng.below(self.vars.len() as u64) as usize;
                self.vars[i].clone()
            }
            5 if !self.loop_vars.is_empty() => {
                // Loop variables are i64; converting them is checked.
                let i = self.rng.below(self.loop_vars.len() as u64) as usize;
                format!("{}({})", self.ty.name, self.loop_vars[i])
            }
            6 => {
                let i = self.index();
                format!("a[{i}]")
            }
            _ => self.literal(),
        }
    }

    fn index(&mut self) -> String {
        if self.rng.chance(85) {
            // Usually in bounds; occasionally out of bounds.
            format!("{}", self.rng.below(5))
        } else {
            let e = self.leaf();
            self.anchor(e)
        }
    }

    fn expr(&mut self, depth: u32) -> String {
        if depth == 0 || self.rng.chance(25) {
            return self.leaf();
        }
        let ops = [
            "+%", "-%", "*%", "+%", "-%", "*%", "+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>",
        ];
        match self.rng.below(12) {
            0 => format!("!({})", self.expr(depth - 1)),
            1 if self.ty.signed => format!("-({})", self.expr(depth - 1)),
            2 => format!("g({},{})", self.expr(depth - 1), self.expr(depth - 1)),
            3 => {
                // An if expression yielding a value.
                let c = self.cond(depth - 1);
                format!(
                    "if {c}{{{}}}else{{{}}}",
                    self.expr(depth - 1),
                    self.expr(depth - 1)
                )
            }
            _ => {
                let op = ops[self.rng.below(ops.len() as u64) as usize];
                let rhs = if (op == "<<" || op == ">>") && self.rng.chance(85) {
                    format!("{}", self.rng.below(u64::from(self.ty.bits)))
                } else {
                    format!("({})", self.expr(depth - 1))
                };
                format!("({}){op}{rhs}", self.expr(depth - 1))
            }
        }
    }

    fn cond(&mut self, depth: u32) -> String {
        let ops = ["<", "<=", ">", ">=", "==", "!="];
        let op = ops[self.rng.below(ops.len() as u64) as usize];
        let l = self.expr(depth);
        let l = self.anchor(l);
        format!("({l}){op}({})", self.expr(depth))
    }

    /// Gives an expression the program's integer type where no type is
    /// expected (a `print` argument, a comparison operand, an index); a
    /// context-typed expression there would default to `i64`.
    fn anchor(&self, e: String) -> String {
        // `| T(0)` leaves the value unchanged and fixes the type.
        format!("({e})|({}(0))", self.ty.name)
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.next_name += 1;
        format!("{prefix}{}", self.next_name)
    }

    fn stmts(&mut self, n: u64, depth: u32) {
        for _ in 0..n {
            self.stmt(depth);
        }
    }

    fn stmt(&mut self, depth: u32) {
        let choice = self.rng.below(10);
        match choice {
            0 | 1 => {
                let name = self.fresh("v");
                let e = self.expr(3);
                let _ = write!(self.out, "var {name}:{}={e};", self.ty.name);
                self.vars.push(name);
            }
            2 | 3 if !self.vars.is_empty() => {
                let i = self.rng.below(self.vars.len() as u64) as usize;
                let e = self.expr(3);
                let _ = write!(self.out, "{}={e};", self.vars[i]);
            }
            4 => {
                let i = self.index();
                let e = self.expr(2);
                let _ = write!(self.out, "a[{i}]={e};");
            }
            5 if depth > 0 => {
                let c = self.cond(2);
                let _ = write!(self.out, "if {c}{{");
                let scope = self.vars.len();
                let k = 1 + self.rng.below(3);
                self.stmts(k, depth - 1);
                self.vars.truncate(scope);
                self.out.push_str("}else{");
                let k = self.rng.below(3);
                self.stmts(k, depth - 1);
                self.vars.truncate(scope);
                self.out.push('}');
            }
            6 if depth > 0 => {
                let iv = self.fresh("k");
                let n = self.rng.below(6);
                let _ = write!(self.out, "for {iv} in 0..{n}{{");
                let scope = self.vars.len();
                self.loop_vars.push(iv.clone());
                let k = 1 + self.rng.below(3);
                self.stmts(k, depth - 1);
                if self.rng.chance(20) {
                    let c = self.cond(1);
                    let _ = write!(self.out, "if {c}{{break;}}");
                }
                self.loop_vars.pop();
                self.vars.truncate(scope);
                self.out.push('}');
            }
            _ => {
                let e = self.expr(3);
                let e = self.anchor(e);
                let _ = write!(self.out, "print({e});");
            }
        }
    }
}

fn generate(seed: u64) -> String {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let ty = TYPES[rng.below(TYPES.len() as u64) as usize];
    let mut g = Gen {
        rng,
        ty,
        vars: Vec::new(),
        loop_vars: Vec::new(),
        next_name: 0,
        out: String::new(),
    };
    // The helper is generated first, over its own parameters only.
    g.vars = vec!["x".into(), "y".into()];
    let body = {
        let saved = std::mem::take(&mut g.out);
        let e = g.leafless_helper();
        g.out = saved;
        e
    };
    let t = ty.name;
    if g.rng.chance(50) {
        g.vars.clear();
        let _ = write!(g.out, "fn g(x:{t},y:{t})->{t}{{{body}}}\nfn main(){{");
    } else {
        // A helper that calls itself as its last action, a few times, with
        // new arguments computed (and possibly trapping) each time.
        let (e1, e2) = (g.leafless_helper(), g.leafless_helper());
        g.vars.clear();
        let n = g.rng.below(5);
        let _ = write!(
            g.out,
            "fn r(x:{t},y:{t},n:i64)->{t}{{if n<=0{{{body}}}else{{r({e1},{e2},n-1)}}}}\n\
             fn g(x:{t},y:{t})->{t}{{r(x,y,{n})}}\nfn main(){{"
        );
    }
    let init: Vec<String> = (0..5).map(|_| g.literal()).collect();
    let _ = write!(g.out, "var a:[{t};5]=[{}];", init.join(","));
    let k = 4 + g.rng.below(8);
    g.stmts(k, 2);
    g.out.push_str("print(a[0]);}\n");
    g.out
}

impl Gen {
    /// The helper body: arithmetic over `x`, `y` and literals, without calls
    /// or array accesses.
    fn leafless_helper(&mut self) -> String {
        fn go(g: &mut Gen, depth: u32) -> String {
            if depth == 0 || g.rng.chance(30) {
                return if g.rng.chance(70) {
                    ["x", "y"][g.rng.below(2) as usize].to_string()
                } else {
                    g.literal()
                };
            }
            let ops = ["+%", "-%", "*%", "+", "-", "*", "/", "%", "&", "|", "^"];
            let op = ops[g.rng.below(ops.len() as u64) as usize];
            format!("({}){op}({})", go(g, depth - 1), go(g, depth - 1))
        }
        go(self, 3)
    }
}

#[test]
fn native_code_agrees_with_the_interpreter() {
    let cases: u64 = std::env::var("TAMP_DIFF_CASES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    let base: u64 = std::env::var("TAMP_DIFF_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x00a7_0001);
    let dir = temp_dir("differential");
    let mut traps = 0;
    for case in 0..cases {
        let seed = base + case;
        let src = generate(seed);
        let path = dir.join(format!("case-{seed}.tamp"));
        std::fs::write(&path, &src).unwrap();
        let p = path.to_str().unwrap();
        let check = tamp(&["check", p]);
        assert_eq!(
            check.status, 0,
            "seed {seed}: generator produced an ill-typed program:\n{src}\n{}",
            check.stderr
        );
        let i = tamp(&["interp", p]);
        // Both engines failing the same way would otherwise count as
        // agreement: every program must run to its end or to a trap.
        assert!(
            i.status == 0 || i.status == 101,
            "seed {seed}: interpreter failed:\n{src}\n{}",
            i.stderr
        );
        let n = tamp(&["run", p]);
        assert_eq!(
            i, n,
            "seed {seed}: interpreter and native code disagree on\n{src}"
        );
        let n0 = tamp(&["run", "-O0", p]);
        assert_eq!(i, n0, "seed {seed}: -O0 native code disagrees on\n{src}");
        if i.status == 101 {
            traps += 1;
        }
    }
    eprintln!("differential: {cases} programs, {traps} ended in a trap");
}

/// Random float programs: `f32` or `f64` arithmetic (`+ - * /`, unary `-`),
/// conversions from integers and to `i64` (which can trap), comparisons,
/// and `print` of floats, so both float arithmetic and the float output
/// format are compared between the engines.
struct FloatGen {
    rng: Rng,
    ty: &'static str,
    max_exp: u64,
    vars: Vec<String>,
    loop_vars: Vec<String>,
    next_name: u32,
    out: String,
}

impl FloatGen {
    fn literal(&mut self) -> String {
        let r = &mut self.rng;
        match r.below(5) {
            0 => format!("{}.0", r.below(10)),
            1 => format!("{}.{}", r.below(1000), r.below(1000)),
            2 => {
                let e = r.below(2 * self.max_exp + 1) as i64 - self.max_exp as i64;
                format!("{}.{}e{e}", 1 + r.below(9), r.below(1000))
            }
            3 => ["0.1", "0.5", "3.0", "1.0e-7", "0.0"][r.below(5) as usize].to_string(),
            _ => format!("{}({})", self.ty, r.below(2000) as i64 - 1000),
        }
    }

    fn leaf(&mut self) -> String {
        if !self.loop_vars.is_empty() && self.rng.chance(20) {
            let k = &self.loop_vars[self.rng.below(self.loop_vars.len() as u64) as usize];
            return format!("{}({k})", self.ty);
        }
        if !self.vars.is_empty() && self.rng.chance(60) {
            return self.vars[self.rng.below(self.vars.len() as u64) as usize].clone();
        }
        self.literal()
    }

    fn expr(&mut self, depth: u32) -> String {
        if depth == 0 || self.rng.chance(30) {
            return self.leaf();
        }
        if self.rng.chance(10) {
            return format!("-({})", self.expr(depth - 1));
        }
        let op = ["+", "-", "*", "/"][self.rng.below(4) as usize];
        format!("({}){op}({})", self.expr(depth - 1), self.expr(depth - 1))
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.next_name += 1;
        format!("{prefix}{}", self.next_name)
    }

    fn stmts(&mut self, n: u64, depth: u32) {
        for _ in 0..n {
            self.stmt(depth);
        }
    }

    fn stmt(&mut self, depth: u32) {
        let t = self.ty;
        match self.rng.below(7) {
            0 | 1 => {
                let name = self.fresh("p");
                let e = self.expr(3);
                let _ = write!(self.out, "let {name}:{t}={e};print({name});");
            }
            2 if !self.vars.is_empty() => {
                let v = self.vars[self.rng.below(self.vars.len() as u64) as usize].clone();
                let e = self.expr(3);
                let _ = write!(self.out, "{v}={e};");
            }
            3 if depth > 0 => {
                let k = self.fresh("k");
                let n = 1 + self.rng.below(5);
                let _ = write!(self.out, "for {k} in 0..{n}{{");
                self.loop_vars.push(k);
                let m = 1 + self.rng.below(3);
                self.stmts(m, depth - 1);
                self.loop_vars.pop();
                self.out.push('}');
            }
            4 if depth > 0 && !self.vars.is_empty() => {
                let v = self.vars[self.rng.below(self.vars.len() as u64) as usize].clone();
                let cmp = ["<", "<=", ">", ">=", "==", "!="][self.rng.below(6) as usize];
                let e = self.expr(2);
                let _ = write!(self.out, "if {v}{cmp}({e}){{");
                self.stmt(depth - 1);
                self.out.push_str("}else{");
                self.stmt(depth - 1);
                self.out.push('}');
            }
            5 if !self.vars.is_empty() && self.rng.chance(30) => {
                // Traps on NaN or out of range, in both engines alike.
                let v = self.vars[self.rng.below(self.vars.len() as u64) as usize].clone();
                let _ = write!(self.out, "print(i64({v}));");
            }
            _ => {
                if let Some(v) = self.vars.first().cloned() {
                    let _ = write!(self.out, "print({v});");
                }
            }
        }
    }
}

fn generate_float(seed: u64) -> String {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let (ty, max_exp) = if rng.chance(50) { ("f64", 300) } else { ("f32", 30) };
    let mut g = FloatGen {
        rng,
        ty,
        max_exp,
        vars: Vec::new(),
        loop_vars: Vec::new(),
        next_name: 0,
        out: String::from("fn main(){"),
    };
    for i in 0..3 {
        let lit = g.literal();
        let _ = write!(g.out, "var v{i}:{ty}={lit};");
        g.vars.push(format!("v{i}"));
    }
    let k = 4 + g.rng.below(8);
    g.stmts(k, 2);
    g.out.push_str("print(v0);print(v1);print(v2);}\n");
    g.out
}

#[test]
fn native_float_code_agrees_with_the_interpreter() {
    let cases: u64 = std::env::var("TAMP_DIFF_CASES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    let base: u64 = std::env::var("TAMP_DIFF_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x00f1_0a70);
    let dir = temp_dir("differential-float");
    let (mut traps, mut lines) = (0, 0);
    for case in 0..cases {
        let seed = base + case;
        let src = generate_float(seed);
        let path = dir.join(format!("case-{seed}.tamp"));
        std::fs::write(&path, &src).unwrap();
        let p = path.to_str().unwrap();
        let check = tamp(&["check", p]);
        assert_eq!(
            check.status, 0,
            "seed {seed}: generator produced an ill-typed program:\n{src}\n{}",
            check.stderr
        );
        let i = tamp(&["interp", p]);
        // Both engines failing the same way would otherwise count as
        // agreement: every program must run to its end or to a trap.
        assert!(
            i.status == 0 || i.status == 101,
            "seed {seed}: interpreter failed:\n{src}\n{}",
            i.stderr
        );
        let n = tamp(&["run", p]);
        assert_eq!(
            i, n,
            "seed {seed}: interpreter and native code disagree on\n{src}"
        );
        let n0 = tamp(&["run", "-O0", p]);
        assert_eq!(i, n0, "seed {seed}: -O0 native code disagrees on\n{src}");
        traps += u32::from(i.status == 101);
        lines += i.stdout.lines().count();
    }
    eprintln!("differential (float): {cases} programs, {lines} lines printed, {traps} ended in a trap");
}

/// Random programs aimed at range analysis, one of three kinds: a running
/// total whose final value lands just below, on, or just past its type's
/// limit, under a `for` loop, a counted `while` loop or nested loops;
/// array indices taken from a loop counter that may be one off either
/// end; or pseudo-random 64-bit values shifted right by amounts that just
/// fit, or just fail to fit, a narrower type or an array. A wrong
/// proof would make native code wrap or write out of bounds where the
/// interpreter traps or reports `TAMP-E9903`.
fn generate_range(seed: u64) -> String {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let ty = TYPES[r.below(TYPES.len() as u64) as usize];
    let (lo, hi) = if ty.signed {
        (-(ty.max() as i128) - 1, ty.max() as i128)
    } else {
        (0, ty.max() as i128)
    };
    let t = ty.name;
    let lit = |v: i128| if v < 0 { format!("-{}", -v) } else { v.to_string() };
    let mut out = String::from("fn main(){");
    if r.chance(30) {
        let unsigned_src = r.chance(50);
        let src = if unsigned_src { "u64" } else { "i64" };
        // An i64 source converts to a signed target (negative values
        // never fit an unsigned one); a u64 source to either.
        let narrow = loop {
            let n = TYPES[r.below(TYPES.len() as u64) as usize];
            if n.bits < 64 && (unsigned_src || n.signed) {
                break n;
            }
        };
        // The smallest amount after which every value fits `narrow`; most
        // programs use it, some one more (fits) or one less (may trap).
        let fit = 64 - narrow.bits + u32::from(unsigned_src && narrow.signed);
        let pick = |r: &mut Rng, fit: u32| match r.below(20) {
            0..=13 => fit,
            14..=16 => fit + 1,
            _ => fit - 1,
        };
        let sh = pick(&mut r, fit);
        // `x >> sa` indexes an array of 2^len_bits elements; a signed
        // value is offset by half the length into 0..len.
        let len_bits = 1 + r.below(13) as u32;
        let len = 1u64 << len_bits;
        let sa = pick(&mut r, 64 - len_bits);
        let index = if unsigned_src {
            format!("x>>{sa}")
        } else {
            format!("(x>>{sa})+{}", len / 2)
        };
        let _ = writeln!(
            out,
            "var x:{src}={};var s=0;var a:[i64;{len}]=[0;{len}];\
             for i in 0..300{{x=(x*%6364136223846793005)+%1442695040888963407;\
             s=s+%i64({}(x>>{sh}));a[{index}]=a[{index}]+%1;}}print(s);print(a[0]);}}",
            r.below(1 << 40),
            narrow.name
        );
        return out;
    }
    if r.chance(35) {
        // Array indices from a counter, possibly one off either end.
        let len = 1 + r.below(64) as i128;
        let off = r.below(3) as i128;
        let j0 = off - i128::from(r.chance(15));
        let j1 = len + off + r.below(3) as i128 - 1;
        let _ = writeln!(
            out,
            "var a:[i64;{len}]=[0;{len}];var j={};while j<{j1}{{a[j-{off}]=j;j=j+1;}}\
             var u=0;for k in 0..{len}{{u=u+a[k];}}print(u);}}",
            lit(j0)
        );
        return out;
    }
    let up = !ty.signed || r.chance(50);
    // Start somewhere between the far limit and the near one (never on the
    // minimum itself, which has no literal).
    let init = {
        let span = (hi - lo) as u128;
        let x = lo + 1 + (u128::from(r.next()) % span) as i128;
        if r.chance(30) { 0.max(lo + 1) } else { x }
    };
    let _ = write!(out, "var s:{t}={};", lit(init));
    let room = if up { hi - init } else { init - lo };
    let per_iter = 1 + r.below(2) as i128;
    let guarded = r.chance(25);
    let form = r.below(3);
    let (runs, header, footer) = match form {
        0 => {
            let n = 1 + r.below(300) as i128;
            (n, format!("for i in 0..{n}{{"), "}".to_string())
        }
        1 => {
            let step = 1 + r.below(3) as i128;
            let start = r.below(20) as i128;
            let n = 1 + r.below(300) as i128;
            let end = start + n * step - r.below(step as u64) as i128;
            (
                n,
                format!("var i={start};while i<{end}{{"),
                format!("i=i+{step};}}"),
            )
        }
        _ => {
            let n1 = 1 + r.below(20) as i128;
            let n2 = 1 + r.below(20) as i128;
            (
                n1 * n2,
                format!("for k in 0..{n1}{{for i in 0..{n2}{{"),
                "}}".to_string(),
            )
        }
    };
    // A step that brings the total near the limit after all runs, off by
    // a little either way.
    let step = (room / (runs * per_iter) + r.below(3) as i128 - 1).clamp(1, hi.min(i128::from(i64::MAX)));
    out.push_str(&header);
    for _ in 0..per_iter {
        let op = if up { "+" } else { "-" };
        if guarded {
            let _ = write!(out, "if i%2==0{{s=s{op}{};}}", lit(step));
        } else {
            let _ = write!(out, "s=s{op}{};", lit(step));
        }
    }
    out.push_str(&footer);
    out.push_str("print(s);}\n");
    out
}

#[test]
fn native_range_code_agrees_with_the_interpreter() {
    let cases: u64 = std::env::var("TAMP_DIFF_CASES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    let base: u64 = std::env::var("TAMP_DIFF_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x00a7_9e00);
    let dir = temp_dir("differential-range");
    let (mut traps, mut proven) = (0, 0);
    for case in 0..cases {
        let seed = base + case;
        let src = generate_range(seed);
        let path = dir.join(format!("case-{seed}.tamp"));
        std::fs::write(&path, &src).unwrap();
        let p = path.to_str().unwrap();
        let i = tamp(&["interp", p]);
        assert!(
            i.status == 0 || i.status == 101,
            "seed {seed}: interpreter failed (a wrong proof reports TAMP-E9903):\n{src}\n{}",
            i.stderr
        );
        let n = tamp(&["run", p]);
        assert_eq!(
            i, n,
            "seed {seed}: interpreter and native code disagree on\n{src}"
        );
        let n0 = tamp(&["run", "-O0", p]);
        assert_eq!(i, n0, "seed {seed}: -O0 native code disagrees on\n{src}");
        traps += u32::from(i.status == 101);
        proven += u32::from(tamp(&["emit-ir", p]).stdout.contains(".proven"));
    }
    eprintln!(
        "differential (range): {cases} programs, {proven} with proven operations, {traps} ended in a trap"
    );
}
