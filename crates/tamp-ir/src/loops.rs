//! Loop rotation.
//!
//! Lowering puts a loop's condition at the top: a header block evaluates
//! it and branches into the body or out of the loop, and the end of the
//! body jumps back to the header. Each iteration then takes two branches,
//! and native code proved sensitive to where such a loop lands in memory
//! (research/benchmarks/experiments/loop-rotation).
//!
//! This pass copies a small one-block header into every block that jumps
//! back to it, so the copy tests the condition at the bottom of the loop
//! and branches straight back into the body. The original header still
//! runs once, on entry. The condition is evaluated exactly as often and at
//! the same points as before, so output and traps are unchanged even if it
//! prints or traps.

use crate::ir::*;

/// Largest header, in instructions, that is copied.
pub const MAX_HEADER_INSTS: usize = 16;

/// Rotates every loop of every function in `m` whose header qualifies.
pub fn rotate_loops(m: &mut Module) {
    for f in &mut m.funcs {
        rotate_function(f);
    }
}

fn rotate_function(f: &mut Function) {
    // Back edges of the function as lowered where `p` ends in a jump to a
    // small header `h` that ends in a branch. They are all chosen before
    // any copy is made, so a block that receives a copy (and so ends in a
    // branch itself) is never taken for a header; and since a header ends
    // in a branch and a back-edge source in a jump, no copy changes a
    // header that is still to be copied.
    let edges: Vec<(usize, usize)> = back_edges(f)
        .into_iter()
        .filter(|&(p, h)| {
            let header = &f.blocks[h];
            p != h
                && header.insts.len() <= MAX_HEADER_INSTS
                && matches!(header.term, Terminator::Branch { .. })
                && f.blocks[p].term == Terminator::Jump(BlockId(h as u32))
        })
        .map(|(p, h)| (h, p))
        .collect();
    for (h, p) in edges {
        let header = f.blocks[h].clone();
        // Fresh temporaries for the copy: the header's are block-local, so
        // renumbering them all is enough.
        let off = f.temps.len() as u32;
        let ids: Vec<Temp> = header.insts.iter().filter_map(Inst::def).collect();
        for &t in &ids {
            let ty = f.temp_type(t);
            f.temps.push(ty);
        }
        let map = |t: Temp| match ids.iter().position(|&x| x == t) {
            Some(k) => Temp(off + k as u32),
            None => unreachable!("header temporaries are defined in the header"),
        };
        let mut insts = header.insts;
        for i in &mut insts {
            i.rename(&map, &|l| l);
        }
        let mut term = header.term;
        term.rename(&map, &|b| b);
        let pb = &mut f.blocks[p];
        pb.insts.extend(insts);
        pb.term = term;
    }
}

/// Edges `(from, to)` whose target is on the depth-first search path from
/// the entry to their source. Tamp's control flow is structured, so these
/// are exactly the edges into a block that dominates their source: the
/// edges that close a loop.
pub fn back_edges(f: &Function) -> Vec<(usize, usize)> {
    let n = f.blocks.len();
    let mut on_path = vec![false; n];
    let mut seen = vec![false; n];
    let mut edges = Vec::new();
    // Explicit stack of (block, next successor index).
    let mut stack = vec![(0usize, 0usize)];
    seen[0] = true;
    on_path[0] = true;
    while let Some(&mut (b, ref mut next)) = stack.last_mut() {
        let succ = successors(&f.blocks[b].term);
        if *next < succ.len() {
            let s = succ[*next];
            *next += 1;
            if on_path[s] {
                edges.push((b, s));
            } else if !seen[s] {
                seen[s] = true;
                on_path[s] = true;
                stack.push((s, 0));
            }
        } else {
            on_path[b] = false;
            stack.pop();
        }
    }
    edges.sort_unstable();
    edges.dedup();
    edges
}

fn successors(t: &Terminator) -> Vec<usize> {
    match *t {
        Terminator::Jump(b) => vec![b.0 as usize],
        Terminator::Branch { then, els, .. } => vec![then.0 as usize, els.0 as usize],
        Terminator::Return(_) | Terminator::Unreachable => vec![],
    }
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

    /// Back edges of the lowered `before` into a small branching header
    /// that still end in that jump in `after`; and checks that no block
    /// outside a back edge received a copy.
    fn unrotated(before: &Function, after: &Function) -> usize {
        let back = back_edges(before);
        let mut left = 0;
        for (p, b) in before.blocks.iter().enumerate() {
            let Terminator::Jump(h) = b.term else { continue };
            let h = h.0 as usize;
            let header = &before.blocks[h];
            let rotatable =
                header.insts.len() <= MAX_HEADER_INSTS && matches!(header.term, Terminator::Branch { .. });
            if back.contains(&(p, h)) && rotatable {
                left += usize::from(after.blocks[p].term == b.term);
            } else {
                assert_eq!(after.blocks[p], *b, "b{p} is not a back edge but was changed");
            }
        }
        left
    }

    /// Rotates `src`, checks that it verifies and runs as before (also after
    /// inlining and range analysis), and returns the number of back edges
    /// in `main` left jumping to a branching block.
    fn check(src: &str) -> usize {
        let before = module(src);
        let mut after = before.clone();
        rotate_loops(&mut after);
        crate::verify::verify_module(&after).expect("rotated IR verifies");
        let expected = run(&before);
        assert_eq!(run(&after), expected);
        let mut full = before.clone();
        crate::inline::inline_calls(&mut full);
        rotate_loops(&mut full);
        crate::ranges::prove_checks(&mut full);
        crate::verify::verify_module(&full).expect("verifies");
        assert_eq!(run(&full), expected);
        let main = after.main.expect("main").0 as usize;
        unrotated(&before.funcs[main], &after.funcs[main])
    }

    #[test]
    fn for_and_while_loops() {
        assert_eq!(check("fn main(){var s=0;for i in 0..10{s=s+i;}print(s);}"), 0);
        assert_eq!(check("fn main(){var i=0;while i<10{print(i);i=i+3;}}"), 0);
        // Nested, counting down, and a loop that never runs.
        assert_eq!(
            check(
                "fn main(){var s=0;for i in 0..5{var j=i;while j>0{s=s+j;j=j-1;}}for k in 3..3{print(k);}print(s);}"
            ),
            0
        );
    }

    #[test]
    fn break_and_continue() {
        assert_eq!(
            check(
                "fn main(){var s=0;for i in 0..20{if i%3==0{continue;}if i>15{break;}s=s+i;}print(s);
                 var j=0;while j<10{j=j+1;if j==4{continue;}print(j);}}"
            ),
            0
        );
    }

    #[test]
    fn conditions_that_print_or_trap_run_as_often_as_before() {
        // The condition calls a function that prints, and the last
        // evaluation traps.
        check("fn c(x:i64)->bool{print(x);x<3}fn main(){var i=0;while c(i){i=i+1;}print(100);}");
        check("fn main(){var i:i8=120;while (i+1)>0{i=i+1;}}");
        check("fn main(){var d=3;var n=0;while (10/d)>0{n=n+1;d=d-1;}print(n);}");
    }

    #[test]
    fn large_or_branching_conditions_are_left_alone() {
        // `&&` makes the condition span several blocks: not rotated, still
        // correct.
        check("fn main(){var i=0;var j=10;while i<j && j>3{i=i+1;j=j-1;}print(i);print(j);}");
    }
}
