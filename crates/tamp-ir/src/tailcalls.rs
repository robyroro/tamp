//! Self tail calls as loops.
//!
//! A function whose result is the result of a call to itself, as in
//! `if y < x { tak(tak(..), tak(..), tak(..)) } else { z }`, need not make
//! that call: it can set its parameters to the arguments and start again.
//! This pass does that for functions whose parameters are all scalars.
//! Parameters are immutable in the IR, so the function first copies them
//! into fresh locals, reads those instead, and the tail call stores the
//! arguments into them and jumps back to the start of the original body.
//!
//! The arguments are evaluated exactly as before, and the call's own
//! effects happen in the same order, so output and traps are unchanged.
//! What changes is stack use: a tail call no longer needs a frame, so a
//! deep tail recursion that ran out of stack (`stack_overflow` in native
//! code, the call-depth limit in the interpreter) may now finish.

use crate::ir::*;

/// Turns the self tail calls of every function in `m` into jumps.
pub fn loop_tail_calls(m: &mut Module) {
    for (i, f) in m.funcs.iter_mut().enumerate() {
        loop_function(f, FuncRef(i as u32));
    }
}

/// The local whose value a block returns: `t = load l; ret t`, or `None`
/// for a block that is just `ret` with no value.
fn returns_local(b: &Block) -> Option<Option<Local>> {
    match (b.insts.as_slice(), &b.term) {
        ([], Terminator::Return(None)) => Some(None),
        ([Inst::Load { dst, local }], Terminator::Return(Some(t))) if dst == t => Some(Some(*local)),
        _ => None,
    }
}

/// Whether block `b` ends with a call to `me` whose result, if any, is
/// what the function returns next. The call is the last instruction, or is
/// followed only by storing its result to a local that a return block
/// then returns.
fn tail_call_at(f: &Function, b: &Block, me: FuncRef) -> bool {
    let n = b.insts.len();
    let (call, store) = match b.insts.as_slice() {
        [.., c @ Inst::Call { .. }, s @ Inst::Store { .. }] => (c, Some(s)),
        [.., c @ Inst::Call { .. }] => (c, None),
        _ => return false,
    };
    let Inst::Call { dst, func, args } = call else {
        return false;
    };
    if *func != me || args.iter().any(|a| matches!(a, Arg::Array(_))) {
        return false;
    }
    // The call's result must not be used by anything else in the block;
    // temporaries are block-local, so nothing outside uses it.
    if let Some(d) = dst
        && b.insts[..n - 1 - usize::from(store.is_some())]
            .iter()
            .any(|i| i.uses().contains(d))
    {
        return false;
    }
    match (store, &b.term, dst) {
        (None, Terminator::Return(r), d) => r == d,
        (None, Terminator::Jump(to), None) => returns_local(&f.blocks[to.0 as usize]) == Some(None),
        (Some(Inst::Store { local, value }), Terminator::Jump(to), Some(d)) => {
            value == d && returns_local(&f.blocks[to.0 as usize]) == Some(Some(*local))
        }
        _ => false,
    }
}

fn loop_function(f: &mut Function, me: FuncRef) {
    let params = f.param_count as usize;
    if f.locals[..params]
        .iter()
        .any(|l| matches!(l, LocalType::Array(..)))
    {
        return;
    }
    let sites: Vec<usize> = (0..f.blocks.len())
        .filter(|&b| tail_call_at(f, &f.blocks[b], me))
        .collect();
    if sites.is_empty() {
        return;
    }
    // Locals that stand in for the parameters.
    let first = f.locals.len() as u32;
    for p in 0..params {
        f.locals.push(f.locals[p]);
    }
    let copy = |l: Local| {
        if (l.0 as usize) < params {
            Local(first + l.0)
        } else {
            l
        }
    };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            i.rename(&|t| t, &copy);
        }
    }
    // The original entry block moves to the end; block 0 becomes a new
    // entry that copies the parameters and jumps to it.
    let body = BlockId(f.blocks.len() as u32);
    let mut entry = Block {
        insts: Vec::new(),
        term: Terminator::Jump(body),
    };
    for p in 0..params {
        let LocalType::Scalar(ty) = f.locals[p] else {
            unreachable!("scalar parameters")
        };
        let t = Temp(f.temps.len() as u32);
        f.temps.push(ty);
        entry.insts.push(Inst::Load {
            dst: t,
            local: Local(p as u32),
        });
        entry.insts.push(Inst::Store {
            local: Local(first + p as u32),
            value: t,
        });
    }
    let old = std::mem::replace(&mut f.blocks[0], entry);
    f.blocks.push(old);
    let to_body = |b: BlockId| if b.0 == 0 { body } else { b };
    for b in &mut f.blocks[1..] {
        b.term.rename(&|t| t, &to_body);
    }
    // Each tail call becomes stores of its arguments and a jump to the
    // body. A call site in the old entry block now sits at `body`.
    for site in sites {
        let b = if site == 0 { body.0 as usize } else { site };
        let blk = &mut f.blocks[b];
        if matches!(blk.insts.last(), Some(Inst::Store { .. })) {
            blk.insts.pop();
        }
        let Some(Inst::Call { args, .. }) = blk.insts.pop() else {
            unreachable!("tail call")
        };
        for (p, a) in args.into_iter().enumerate() {
            let Arg::Temp(value) = a else {
                unreachable!("scalar arguments")
            };
            blk.insts.push(Inst::Store {
                local: Local(first + p as u32),
                value,
            });
        }
        blk.term = Terminator::Jump(body);
    }
    crate::lower::remove_unreachable_blocks(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(src: &str) -> Module {
        let (p, d) = tamp_syntax::parse_source(src);
        assert!(d.is_empty(), "{d:#?}");
        let (h, d) = tamp_sema::check_program(&p, tamp_sema::Options { require_main: true });
        assert!(d.is_empty(), "{d:#?}");
        crate::lower_program(&h)
    }

    fn run(m: &Module) -> (String, String) {
        let mut out = Vec::new();
        let r = crate::interp::run(m, crate::interp::Limits::default(), &mut out);
        (String::from_utf8(out).expect("utf-8"), format!("{r:?}"))
    }

    fn calls(f: &Function) -> usize {
        f.blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter(|i| matches!(i, Inst::Call { .. }))
            .count()
    }

    /// Transforms `src`, checks that it verifies and runs as before (also
    /// with the rest of the optimizing pipeline), and returns the number
    /// of calls left in function `name`.
    fn check(src: &str, name: &str) -> usize {
        let before = module(src);
        let mut after = before.clone();
        loop_tail_calls(&mut after);
        crate::verify::verify_module(&after).expect("transformed IR verifies");
        let expected = run(&before);
        assert_eq!(run(&after), expected, "{src}");
        let mut full = before.clone();
        crate::inline::inline_calls(&mut full);
        loop_tail_calls(&mut full);
        crate::loops::rotate_loops(&mut full);
        crate::ranges::prove_checks(&mut full);
        crate::verify::verify_module(&full).expect("verifies");
        assert_eq!(run(&full), expected, "{src}");
        let f = after.funcs.iter().find(|f| f.name == name).expect("function");
        calls(f)
    }

    #[test]
    fn tail_calls_become_jumps() {
        let tak =
            "fn tak(x:i64,y:i64,z:i64)->i64{if y<x{tak(tak(x-1,y,z),tak(y-1,z,x),tak(z-1,x,y))}else{z}}";
        assert_eq!(check(&format!("{tak}fn main(){{print(tak(12,8,4));}}"), "tak"), 3);
        // A tail call as the whole body, in `else`, and in a function
        // without a result.
        let gcd = "fn gcd(a:u64,b:u64)->u64{if b==0{a}else{gcd(b,a%b)}}";
        assert_eq!(
            check(&format!("{gcd}fn main(){{print(gcd(1071,462));}}"), "gcd"),
            0
        );
        let count = "fn count(n:i64){if n>0{print(n);count(n-1);}}";
        assert_eq!(check(&format!("{count}fn main(){{count(3);}}"), "count"), 0);
        let sum = "fn sum(n:i64,acc:i64)->i64{if n==0{return acc;}sum(n-1,acc+n)}";
        assert_eq!(check(&format!("{sum}fn main(){{print(sum(100,0));}}"), "sum"), 0);
    }

    #[test]
    fn calls_that_are_not_tail_calls_stay() {
        // The result is used, another function is called, or an array is
        // passed.
        let f = "fn f(n:i64)->i64{if n==0{0}else{f(n-1)+1}}";
        assert_eq!(check(&format!("{f}fn main(){{print(f(10));}}"), "f"), 1);
        let ab = "fn b(n:i64)->i64{n}fn a(n:i64)->i64{if n>0{b(n-1)}else{0}}";
        assert_eq!(check(&format!("{ab}fn main(){{print(a(4));}}"), "a"), 1);
        let arr = "fn g(x:[i64;2],n:i64)->i64{if n==0{x[1]}else{g(x,n-1)}}";
        assert_eq!(check(&format!("{arr}fn main(){{print(g([1,2],3));}}"), "g"), 1);
    }

    #[test]
    fn arguments_and_traps_are_unchanged() {
        // Arguments read every parameter before any is set again.
        let swap = "fn s(a:i64,b:i64,n:i64)->i64{if n==0{(a*10)+b}else{s(b,a,n-1)}}";
        assert_eq!(check(&format!("{swap}fn main(){{print(s(1,2,3));}}"), "s"), 0);
        // An argument that traps on the last round, and one that prints.
        let t = "fn t(x:i8)->i8{if x<0{x}else{t(x+1)}}";
        assert_eq!(check(&format!("{t}fn main(){{print(t(120));}}"), "t"), 0);
        let p = "fn p(x:i64)->i64{print(x);x}fn q(n:i64)->i64{if n==0{0}else{q(p(n-1))}}";
        assert_eq!(check(&format!("{p}fn main(){{print(q(3));}}"), "q"), 1);
    }

    #[test]
    fn deep_tail_recursion_no_longer_runs_out() {
        let src = "fn d(n:i64,acc:i64)->i64{if n==0{acc}else{d(n-1,acc+1)}}fn main(){print(d(1000000,0));}";
        let mut m = module(src);
        assert_eq!(run(&m).1, "Err(CallDepthExceeded)");
        loop_tail_calls(&mut m);
        assert_eq!(run(&m).0, "1000000\n");
    }
}
