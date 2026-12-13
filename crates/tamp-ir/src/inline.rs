//! Inlining of small leaf functions.
//!
//! A call is replaced by a copy of the callee's body when the callee makes
//! no calls itself, declares no arrays of its own, and has at most
//! [`MAX_INSTS`] instructions. Rounds repeat until no call is left to a
//! function of that kind, so a function that becomes a small leaf once its
//! own calls are inlined is inlined in turn. Recursive functions are never
//! leaves, so they are never inlined.
//!
//! The copy gets fresh locals for the callee's scalar parameters and
//! locals, and fresh temporaries. An array parameter becomes the caller's
//! array: parameters are read-only, and the caller cannot change the array
//! while the callee runs. A callee of one block is spliced into the
//! calling block. Otherwise the calling block is split after the call: the
//! callee's blocks follow it, each `return` stores the result in a local
//! and jumps to the continuation, and temporaries used after the call are
//! carried across in locals, because temporaries are block-local.
//!
//! Inlining changes no result and no trap: the copied instructions are the
//! callee's and run in the same order. It does change frame sizes, so the
//! depth at which native recursion traps with `stack_overflow`
//! (SPECIFICATION.md §6.7) depends on it.

use std::collections::HashMap;

use crate::ir::*;

/// Largest callee, in instructions, that is inlined.
pub const MAX_INSTS: usize = 64;

/// Inlines every call to a small leaf function in `m`.
pub fn inline_calls(m: &mut Module) {
    loop {
        let candidates: Vec<bool> = m.funcs.iter().map(inlinable).collect();
        let mut changed = false;
        for fi in 0..m.funcs.len() {
            while let Some((b, i, g)) = find_call(&m.funcs[fi], &candidates) {
                let callee = m.funcs[g].clone();
                inline_at(&mut m.funcs[fi], b, i, &callee);
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

fn inlinable(f: &Function) -> bool {
    let insts: usize = f.blocks.iter().map(|b| b.insts.len()).sum();
    insts <= MAX_INSTS
        && f.locals[f.param_count as usize..]
            .iter()
            .all(|l| matches!(l, LocalType::Scalar(_)))
        && f.blocks
            .iter()
            .all(|b| b.insts.iter().all(|i| !matches!(i, Inst::Call { .. })))
}

fn find_call(f: &Function, candidates: &[bool]) -> Option<(usize, usize, usize)> {
    for (b, block) in f.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            if let Inst::Call { func, .. } = inst
                && candidates[func.0 as usize]
            {
                return Some((b, i, func.0 as usize));
            }
        }
    }
    None
}

fn new_local(f: &mut Function, t: LocalType) -> Local {
    f.locals.push(t);
    Local(f.locals.len() as u32 - 1)
}

fn new_temp(f: &mut Function, t: Type) -> Temp {
    f.temps.push(t);
    Temp(f.temps.len() as u32 - 1)
}

/// Replaces the call `f.blocks[b].insts[i]` by the body of `g`.
fn inline_at(f: &mut Function, b: usize, i: usize, g: &Function) {
    let Inst::Call { dst, args, .. } = f.blocks[b].insts[i].clone() else {
        unreachable!("find_call returns calls")
    };
    let block = std::mem::replace(
        &mut f.blocks[b],
        Block {
            insts: Vec::new(),
            term: Terminator::Unreachable,
        },
    );
    let mut pre = block.insts;
    let post = pre.split_off(i + 1);
    pre.pop();

    // The callee's locals in the caller, binding scalar parameters.
    let mut lmap = Vec::with_capacity(g.locals.len());
    for (k, &lt) in g.locals.iter().enumerate() {
        if k < g.param_count as usize {
            match (&args[k], lt) {
                (Arg::Array(l), LocalType::Array(..)) => lmap.push(*l),
                (Arg::Temp(t), LocalType::Scalar(_)) => {
                    let l = new_local(f, lt);
                    pre.push(Inst::Store { local: l, value: *t });
                    lmap.push(l);
                }
                _ => unreachable!("the verifier checks argument kinds"),
            }
        } else {
            lmap.push(new_local(f, lt));
        }
    }
    let toff = f.temps.len() as u32;
    f.temps.extend_from_slice(&g.temps);
    let tm = |t: Temp| Temp(t.0 + toff);
    let lm = |l: Local| lmap[l.0 as usize];
    let copy = |x: &Inst| {
        let mut x = x.clone();
        x.rename(&tm, &lm);
        x
    };

    if let [only] = g.blocks.as_slice()
        && let Terminator::Return(r) = only.term
    {
        pre.extend(only.insts.iter().map(copy));
        let mut rename = HashMap::new();
        if let (Some(d), Some(r)) = (dst, r) {
            rename.insert(d, tm(r));
        }
        let t = |t: Temp| *rename.get(&t).unwrap_or(&t);
        pre.extend(post.into_iter().map(|mut x| {
            x.rename(&t, &|l| l);
            x
        }));
        let mut term = block.term;
        term.rename(&t, &|b| b);
        f.blocks[b] = Block { insts: pre, term };
        return;
    }

    // Temporaries defined before the call and used after it.
    let mut used: Vec<Temp> = post.iter().flat_map(Inst::uses).collect();
    used.extend(block.term.used());
    let mut cont = Vec::new();
    let mut rename = HashMap::new();
    for t in pre.iter().filter_map(Inst::def).collect::<Vec<_>>() {
        if used.contains(&t) && !rename.contains_key(&t) {
            let ty = f.temp_type(t);
            let l = new_local(f, LocalType::Scalar(ty));
            pre.push(Inst::Store { local: l, value: t });
            let t2 = new_temp(f, ty);
            cont.push(Inst::Load { dst: t2, local: l });
            rename.insert(t, t2);
        }
    }
    let result = g.ret.map(|t| new_local(f, LocalType::Scalar(t)));
    if let (Some(d), Some(l)) = (dst, result) {
        cont.push(Inst::Load { dst: d, local: l });
    }
    let rt = |t: Temp| *rename.get(&t).unwrap_or(&t);
    cont.extend(post.into_iter().map(|mut x| {
        x.rename(&rt, &|l| l);
        x
    }));
    let mut cont_term = block.term;
    cont_term.rename(&rt, &|b| b);

    // Layout: blocks up to `b`, the callee's, the continuation, the rest.
    let n = g.blocks.len() as u32;
    let b32 = b as u32;
    let old = |id: BlockId| if id.0 > b32 { BlockId(id.0 + n + 1) } else { id };
    let cont_id = BlockId(b32 + 1 + n);
    let mut blocks = std::mem::take(&mut f.blocks);
    let rest = blocks.split_off(b + 1);
    blocks[b] = Block {
        insts: pre,
        term: Terminator::Jump(BlockId(b32 + 1)),
    };
    for gb in &g.blocks {
        let mut insts: Vec<Inst> = gb.insts.iter().map(copy).collect();
        let term = match gb.term {
            Terminator::Return(r) => {
                if let (Some(r), Some(l)) = (r, result) {
                    insts.push(Inst::Store {
                        local: l,
                        value: tm(r),
                    });
                }
                Terminator::Jump(cont_id)
            }
            ref other => {
                let mut t = other.clone();
                t.rename(&tm, &|id| BlockId(id.0 + b32 + 1));
                t
            }
        };
        blocks.push(Block { insts, term });
    }
    blocks.push(Block {
        insts: cont,
        term: cont_term,
    });
    blocks.extend(rest);
    // Old blocks, and the continuation (which has the old terminator).
    for (k, blk) in blocks.iter_mut().enumerate() {
        let k = k as u32;
        if k < b32 || k >= cont_id.0 {
            blk.term.rename(&|t| t, &old);
        }
    }
    f.blocks = blocks;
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

    /// Inlines `src`, checks that the result verifies, that `main` has
    /// `left` calls, and that it runs exactly as before, also after range
    /// analysis.
    fn check(src: &str, left: usize) -> String {
        let before = module(src);
        let mut after = before.clone();
        inline_calls(&mut after);
        crate::verify::verify_module(&after).expect("inlined IR verifies");
        let main = &after.funcs[after.main.expect("main").0 as usize];
        assert_eq!(calls(main), left, "{}", crate::print::print_module(&after));
        let expected = run(&before);
        assert_eq!(run(&after), expected);
        crate::ranges::prove_checks(&mut after);
        assert_eq!(run(&after), expected);
        expected.0
    }

    #[test]
    fn single_block_callees() {
        let out = check(
            "fn a(i:i64,j:i64)->f64{1.0/f64((((i+j)*((i+j)+1))/2)+(i+1))}
             fn main(){var s=0.0;for i in 0..30{for j in 0..30{s=s+a(i,j);}}print(s);}",
            0,
        );
        assert!(!out.is_empty());
        // The result feeds an expression begun before the call, and a
        // callee without a result.
        check(
            "fn sq(x:i64)->i64{x*x}fn p(x:i64){print(x);}fn main(){let y=3;p(y+sq(y));p(sq(sq(y)));}",
            0,
        );
    }

    #[test]
    fn multi_block_callees() {
        // Loops, early returns, branches, an array parameter, and values
        // computed before the call and used after it.
        check(
            "fn slot(t:[u64;64],k:u64)->u64{var h=k%64;while t[h]!=0 && t[h]!=k{h=(h+1)&63;}h}
             fn sign(x:i64)->i64{if x<0{return -1;}if x==0{0}else{1}}
             fn main(){var t:[u64;64]=[0;64];
               for i in 0..40{let k=u64(i*7)+1;let a=i*3;t[slot(t,k)]=k;print(a+sign(i-20));}
               print(sign(-5)+(sign(0)*10));}",
            0,
        );
    }

    #[test]
    fn traps_are_unchanged() {
        check(
            "fn d(x:i64,y:i64)->i64{x/y}fn main(){print(1);print(d(4,0));print(2);}",
            0,
        );
        check(
            "fn m(x:i8)->i8{x*x}fn main(){var s:i8=0;for i in 0..20{s=m(i8(i));print(s);}}",
            0,
        );
    }

    #[test]
    fn what_is_not_inlined() {
        // Recursion, a callee with its own array, and a large callee.
        check(
            "fn f(n:i64)->i64{if n==0{0}else{f(n-1)+1}}fn main(){print(f(10));}",
            1,
        );
        check(
            "fn g(x:i64)->i64{let a=[x;4];a[0]+a[3]}fn main(){print(g(2));}",
            1,
        );
        let big = "x=x+%1;".repeat(MAX_INSTS);
        check(
            &format!("fn h(y:i64)->i64{{var x=y;{big}x}}fn main(){{print(h(1));}}"),
            1,
        );
    }

    #[test]
    fn nested_leaves_are_inlined_in_rounds() {
        // `xs` is inlined into `two`, which then is a small leaf itself.
        check(
            "fn xs(x:u64)->u64{let a=x^(x<<13);let b=a^(a>>7);b^(b<<17)}
             fn two(x:u64)->u64{xs(xs(x))}
             fn main(){var x:u64=88172645463325252;for i in 0..10{x=two(x);print(x);}}",
            0,
        );
    }
}
