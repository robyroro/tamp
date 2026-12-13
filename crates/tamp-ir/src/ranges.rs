//! Interval analysis that proves checked integer `+`, `-` and `*` cannot
//! overflow, and marks them `add.proven`, `sub.proven`, `mul.proven`.
//!
//! Native code emits proven operations without an overflow check. The
//! reference interpreter still checks them and reports an internal error if
//! one overflows (`InterpError::ProofViolated`), so every interpreter run is
//! also a test of this analysis.
//!
//! The analysis tracks one interval of mathematical values per integer
//! scalar local, at the entry of each block, and the interval of each
//! integer temporary inside a block. It is sound by construction:
//!
//! - Anything not modelled (call results, array elements, bitwise operators
//!   other than the cases below, conversions from floats) gets the full
//!   range of its type. Locals that are not parameters also start at the
//!   full range, so the analysis does not rely on locals starting zeroed.
//! - A checked operation's result is limited to its type's range, because
//!   execution only continues past it if it did not trap.
//! - A conditional branch on `cmp a b` narrows a local on each outgoing
//!   edge only when the operand was loaded from that local and the block
//!   does not store to the local after the load. Locals are private to their
//!   frame and cannot be referenced, so nothing else can change them.
//! - Loops: at a loop head (the target of a back edge in a depth-first
//!   search; every cycle has one), after its entry state has changed
//!   `WIDEN_AFTER` times, any bound that still moves jumps to the next
//!   threshold: an integer constant of the function, or one more or less
//!   than one, or else the type's limit. There are finitely many, so the
//!   fixpoint is reached in a bounded number of steps. Other
//!   blocks are not widened, so a loop body keeps the bound its loop
//!   condition gives it. If the fixpoint is not reached within `MAX_STEPS`,
//!   the function is left unchanged.

use crate::ir::{BinOp, BlockId, CmpOp, Const, Function, Inst, LocalType, Module, Terminator, Type, UnOp};
use std::collections::VecDeque;

/// Interval of mathematical values, `lo <= hi`.
type Iv = (i128, i128);

const WIDEN_AFTER: u32 = 3;
const MAX_STEPS: usize = 200_000;

/// Marks every checked `+ - *` that cannot overflow as proven. Returns the
/// number of operations marked.
pub fn prove_no_overflow(m: &mut Module) -> usize {
    m.funcs.iter_mut().map(prove_function).sum()
}

fn full(t: Type) -> Iv {
    t.int_range()
}

fn within(iv: Iv, t: Type) -> bool {
    let (lo, hi) = t.int_range();
    iv.0 >= lo && iv.1 <= hi
}

fn clamp(iv: Iv, t: Type) -> Iv {
    let (lo, hi) = t.int_range();
    let r = (iv.0.max(lo), iv.1.min(hi));
    // An empty result means the operation always traps; any interval is
    // sound for code that never runs.
    if r.0 > r.1 { full(t) } else { r }
}

fn join(a: Iv, b: Iv) -> Iv {
    (a.0.min(b.0), a.1.max(b.1))
}

/// Exact interval of `a op b` in unbounded arithmetic, or `None` if it may
/// exceed `i128` (then nothing is proven).
fn exact(op: BinOp, a: Iv, b: Iv) -> Option<Iv> {
    match op {
        BinOp::Add | BinOp::AddWrap => Some((a.0.checked_add(b.0)?, a.1.checked_add(b.1)?)),
        BinOp::Sub | BinOp::SubWrap => Some((a.0.checked_sub(b.1)?, a.1.checked_sub(b.0)?)),
        BinOp::Mul | BinOp::MulWrap => {
            let c = [
                a.0.checked_mul(b.0)?,
                a.0.checked_mul(b.1)?,
                a.1.checked_mul(b.0)?,
                a.1.checked_mul(b.1)?,
            ];
            Some((*c.iter().min()?, *c.iter().max()?))
        }
        _ => None,
    }
}

/// Interval of a binary operation's result on type `t`, and whether a
/// checked `+ - *` provably does not overflow.
fn binary(op: BinOp, t: Type, a: Iv, b: Iv) -> (Iv, bool) {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul => match exact(op, a, b) {
            Some(r) if within(r, t) => (r, true),
            Some(r) => (clamp(r, t), false),
            None => (full(t), false),
        },
        BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap => match exact(op, a, b) {
            Some(r) if within(r, t) => (r, false),
            _ => (full(t), false),
        },
        BinOp::Div if b.0 >= 1 => {
            // A positive divisor gives |q| <= |a| with the sign of `a`.
            (clamp((a.0.min(0), a.1.max(0)), t), false)
        }
        BinOp::Rem if b.0 >= 1 || b.1 <= -1 => {
            // |r| < |b|, |r| <= |a|, and r has the sign of the dividend.
            let m = b.0.abs().max(b.1.abs()) - 1;
            let lo = if a.0 >= 0 { 0 } else { (-m).max(a.0) };
            let hi = if a.1 <= 0 { 0 } else { m.min(a.1) };
            (clamp((lo, hi), t), false)
        }
        BinOp::And if a.0 >= 0 || b.0 >= 0 => {
            // The result's bits are a subset of a nonnegative operand's.
            let hi = match (a.0 >= 0, b.0 >= 0) {
                (true, true) => a.1.min(b.1),
                (true, false) => a.1,
                _ => b.1,
            };
            ((0, hi), false)
        }
        BinOp::Shr if a.0 >= 0 => ((0, a.1), false),
        _ => (full(t), false),
    }
}

fn negate(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
        CmpOp::Lt => CmpOp::Ge,
        CmpOp::Le => CmpOp::Gt,
        CmpOp::Gt => CmpOp::Le,
        CmpOp::Ge => CmpOp::Lt,
    }
}

/// `a op b` as `b op' a`.
fn mirror(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
        o => o,
    }
}

/// Narrows `x` to the values for which `x op y` can hold for some `y` in
/// the interval; `None` if there are none.
fn refine(x: Iv, op: CmpOp, y: Iv) -> Option<Iv> {
    let (mut lo, mut hi) = x;
    match op {
        CmpOp::Lt => hi = hi.min(y.1 - 1),
        CmpOp::Le => hi = hi.min(y.1),
        CmpOp::Gt => lo = lo.max(y.0 + 1),
        CmpOp::Ge => lo = lo.max(y.0),
        CmpOp::Eq => {
            lo = lo.max(y.0);
            hi = hi.min(y.1);
        }
        CmpOp::Ne => {
            if y.0 == y.1 {
                if lo == y.0 {
                    lo += 1;
                }
                if hi == y.0 {
                    hi -= 1;
                }
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// Where an integer temporary came from, for branch refinement.
#[derive(Clone, Copy)]
enum Origin {
    None,
    /// Loaded from a local at this instruction index.
    Load(usize, u32),
    /// Comparison result.
    Cmp(CmpOp, u32, u32),
}

struct Analysis<'a> {
    f: &'a Function,
    /// Integer type of each local, if it is an integer scalar.
    int_local: Vec<Option<Type>>,
}

impl Analysis<'_> {
    /// Runs block `b` from entry state `st`. Calls `mark(index, proven)` for
    /// each checked `+ - *` on integers. Returns the state on each outgoing
    /// edge that can be taken.
    fn transfer(
        &self,
        b: usize,
        mut st: Vec<Iv>,
        mut mark: impl FnMut(usize, bool),
    ) -> Vec<(BlockId, Vec<Iv>)> {
        let f = self.f;
        let block = &f.blocks[b];
        let mut iv: Vec<Option<Iv>> = vec![None; f.temps.len()];
        let mut origin = vec![Origin::None; f.temps.len()];
        let mut last_store = vec![None::<usize>; f.locals.len()];
        let int = |t: crate::ir::Temp| {
            let ty = f.temp_type(t);
            ty.is_int().then_some(ty)
        };
        for (i, inst) in block.insts.iter().enumerate() {
            match inst {
                Inst::Const {
                    dst,
                    value: Const::Int(_, v),
                } => iv[dst.0 as usize] = Some((*v, *v)),
                Inst::Load { dst, local } => {
                    if self.int_local[local.0 as usize].is_some() {
                        iv[dst.0 as usize] = Some(st[local.0 as usize]);
                        origin[dst.0 as usize] = Origin::Load(i, local.0);
                    }
                }
                Inst::Store { local, value } => {
                    if let Some(t) = self.int_local[local.0 as usize] {
                        st[local.0 as usize] = iv[value.0 as usize].unwrap_or(full(t));
                        last_store[local.0 as usize] = Some(i);
                    }
                }
                Inst::Binary { dst, op, a, b } => {
                    if let Some(t) = int(*dst) {
                        let x = iv[a.0 as usize].unwrap_or(full(t));
                        let y = iv[b.0 as usize].unwrap_or(full(t));
                        let (r, proven) = binary(*op, t, x, y);
                        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
                            mark(i, proven);
                        }
                        iv[dst.0 as usize] = Some(r);
                    }
                }
                Inst::Unary { dst, op, a } => {
                    if let Some(t) = int(*dst) {
                        let x = iv[a.0 as usize].unwrap_or(full(t));
                        let r = match op {
                            UnOp::Neg => clamp((-x.1, -x.0), t),
                            UnOp::Not if t.is_signed() => (-x.1 - 1, -x.0 - 1),
                            UnOp::Not => {
                                let max = t.int_range().1;
                                (max - x.1, max - x.0)
                            }
                        };
                        iv[dst.0 as usize] = Some(r);
                    }
                }
                Inst::Convert { dst, a } => {
                    if let Some(t) = int(*dst) {
                        // Integer targets trap unless the value fits.
                        let r = match iv[a.0 as usize] {
                            Some(x) if int(*a).is_some() => clamp(x, t),
                            _ => full(t),
                        };
                        iv[dst.0 as usize] = Some(r);
                    }
                }
                Inst::Cmp { dst, op, a, b } => {
                    if int(*a).is_some() {
                        origin[dst.0 as usize] = Origin::Cmp(*op, a.0, b.0);
                    }
                }
                Inst::LoadElem { dst, .. } | Inst::Call { dst: Some(dst), .. } => {
                    if let Some(t) = int(*dst) {
                        iv[dst.0 as usize] = Some(full(t));
                    }
                }
                _ => {}
            }
        }
        match block.term {
            Terminator::Jump(to) => vec![(to, st)],
            Terminator::Branch { cond, then, els } => {
                let Origin::Cmp(op, a, b) = origin[cond.0 as usize] else {
                    return vec![(then, st.clone()), (els, st)];
                };
                let mut out = Vec::new();
                for (to, op) in [(then, op), (els, negate(op))] {
                    if let Some(s) = self.narrow(&st, &iv, &origin, &last_store, op, a, b) {
                        out.push((to, s));
                    }
                }
                out
            }
            Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
        }
    }

    /// State after `a op b` is known to hold; `None` if it cannot hold.
    #[allow(clippy::too_many_arguments)]
    fn narrow(
        &self,
        st: &[Iv],
        iv: &[Option<Iv>],
        origin: &[Origin],
        last_store: &[Option<usize>],
        op: CmpOp,
        a: u32,
        b: u32,
    ) -> Option<Vec<Iv>> {
        let mut s = st.to_vec();
        let (Some(x), Some(y)) = (iv[a as usize], iv[b as usize]) else {
            return Some(s);
        };
        for (t, op, other) in [(a, op, y), (b, mirror(op), x)] {
            if let Origin::Load(at, l) = origin[t as usize] {
                // Only if the local still holds the loaded value.
                if last_store[l as usize].is_none_or(|s| s < at) {
                    s[l as usize] = refine(s[l as usize], op, other)?;
                }
            }
        }
        // Even without a local to narrow, an impossible comparison makes
        // the edge unreachable.
        refine(x, op, y)?;
        Some(s)
    }
}

fn successors(t: &Terminator) -> Vec<usize> {
    match t {
        Terminator::Jump(b) => vec![b.0 as usize],
        Terminator::Branch { then, els, .. } => vec![then.0 as usize, els.0 as usize],
        Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
    }
}

/// Targets of back edges in a depth-first search from the entry block.
fn loop_heads(f: &Function) -> Vec<bool> {
    let n = f.blocks.len();
    let mut head = vec![false; n];
    // 0 = unvisited, 1 = on the DFS stack, 2 = finished.
    let mut state = vec![0u8; n];
    let mut stack = vec![(0usize, 0usize)];
    state[0] = 1;
    while let Some(&mut (b, ref mut next)) = stack.last_mut() {
        let succ = successors(&f.blocks[b].term);
        if let Some(&s) = succ.get(*next) {
            *next += 1;
            match state[s] {
                0 => {
                    state[s] = 1;
                    stack.push((s, 0));
                }
                1 => head[s] = true,
                _ => {}
            }
        } else {
            state[b] = 2;
            stack.pop();
        }
    }
    head
}

fn prove_function(f: &mut Function) -> usize {
    let int_local: Vec<Option<Type>> = f
        .locals
        .iter()
        .map(|l| match l {
            LocalType::Scalar(t) if t.is_int() => Some(*t),
            _ => None,
        })
        .collect();
    let init: Vec<Iv> = int_local.iter().map(|t| t.map_or((0, 0), full)).collect();
    let heads = loop_heads(f);
    let mut thresholds: Vec<i128> = f
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            Inst::Const {
                value: Const::Int(_, v),
                ..
            } => Some(*v),
            _ => None,
        })
        .flat_map(|v| [v - 1, v, v + 1])
        .collect();
    thresholds.sort_unstable();
    thresholds.dedup();
    let a = Analysis { f, int_local };
    let n = f.blocks.len();
    let mut entry: Vec<Option<Vec<Iv>>> = vec![None; n];
    let mut changes = vec![0u32; n];
    entry[0] = Some(init);
    let mut work: VecDeque<usize> = VecDeque::from([0]);
    let mut queued = vec![false; n];
    queued[0] = true;
    let mut steps = 0;
    while let Some(b) = work.pop_front() {
        queued[b] = false;
        steps += 1;
        if steps > MAX_STEPS {
            return 0;
        }
        let st = entry[b].clone().expect("queued blocks are reachable");
        for (to, out) in a.transfer(b, st, |_, _| {}) {
            let to = to.0 as usize;
            let new = match &entry[to] {
                None => out,
                Some(old) => {
                    let mut j: Vec<Iv> = old.iter().zip(&out).map(|(o, n)| join(*o, *n)).collect();
                    if heads[to] && changes[to] >= WIDEN_AFTER {
                        for (l, t) in a.int_local.iter().enumerate() {
                            if let Some(t) = t {
                                let (lo, hi) = t.int_range();
                                if j[l].0 < old[l].0 {
                                    let k = thresholds.partition_point(|&c| c <= j[l].0);
                                    j[l].0 = thresholds[..k]
                                        .iter()
                                        .rev()
                                        .find(|&&c| c >= lo)
                                        .copied()
                                        .unwrap_or(lo);
                                }
                                if j[l].1 > old[l].1 {
                                    let k = thresholds.partition_point(|&c| c < j[l].1);
                                    j[l].1 =
                                        thresholds[k..].iter().find(|&&c| c <= hi).copied().unwrap_or(hi);
                                }
                            }
                        }
                    }
                    if &j == old {
                        continue;
                    }
                    j
                }
            };
            entry[to] = Some(new);
            changes[to] += 1;
            if !queued[to] {
                queued[to] = true;
                work.push_back(to);
            }
        }
    }
    let mut proven = Vec::new();
    for (b, st) in entry.iter().enumerate() {
        if let Some(st) = st {
            a.transfer(b, st.clone(), |i, p| {
                if p {
                    proven.push((b, i));
                }
            });
        }
    }
    for &(b, i) in &proven {
        if let Inst::Binary { op, .. } = &mut f.blocks[b].insts[i] {
            *op = match *op {
                BinOp::Add => BinOp::AddProven,
                BinOp::Sub => BinOp::SubProven,
                BinOp::Mul => BinOp::MulProven,
                other => other,
            };
        }
    }
    proven.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(src: &str) -> Module {
        let (p, d) = tamp_syntax::parse_source(src);
        assert!(d.is_empty(), "{d:#?}");
        let (h, d) = tamp_sema::check_program(&p, tamp_sema::Options { require_main: false });
        assert!(d.is_empty(), "{d:#?}");
        crate::lower_program(&h)
    }

    /// Names of the arithmetic operations in `f`, in block order.
    fn ops(src: &str) -> Vec<&'static str> {
        let mut m = module(src);
        prove_no_overflow(&mut m);
        crate::verify::verify_module(&m).expect("still valid");
        let mut v = Vec::new();
        for f in &m.funcs {
            for b in &f.blocks {
                for i in &b.insts {
                    if let Inst::Binary { op, .. } = i
                        && matches!(
                            op,
                            BinOp::Add
                                | BinOp::Sub
                                | BinOp::Mul
                                | BinOp::AddProven
                                | BinOp::SubProven
                                | BinOp::MulProven
                        )
                    {
                        v.push(op.name());
                    }
                }
            }
        }
        v
    }

    #[test]
    fn counted_while_loop() {
        let v = ops("fn main(){var s=0;var i=0;while i<200000000{s=s+((i*i)%1000003);i=i+1;}print(s);}");
        assert_eq!(v, ["mul.proven", "add", "add.proven"]);
    }

    #[test]
    fn bounds_at_the_type_limit() {
        // i < MAX leaves room for +1; i <= MAX does not.
        assert_eq!(
            ops("fn f(){var i=0;while i<9223372036854775807{i=i+1;}}"),
            ["add.proven"]
        );
        assert_eq!(
            ops("fn f(){var i=0;while i<=9223372036854775807{i=i+1;}}"),
            ["add"]
        );
        assert_eq!(ops("fn f(){var i:u8=0;while i<255{i=i+1;}}"), ["add.proven"]);
        assert_eq!(ops("fn f(){var i:u8=0;while i<=255{i=i+1;}}"), ["add"]);
        assert_eq!(ops("fn f(){var i:i8=0;while i<127{i=i+1;}}"), ["add.proven"]);
    }

    #[test]
    fn unknown_values_stay_checked() {
        assert_eq!(ops("fn f(x:i64)->i64{x+1}"), ["add"]);
        assert_eq!(ops("fn g()->i64{3}fn f()->i64{g()+1}"), ["add"]);
        assert_eq!(ops("fn f(a:[i64;3])->i64{a[0]+1}"), ["add"]);
        assert_eq!(ops("fn f(x:f64)->i64{i64(x)+1}"), ["add"]);
        // A conversion bounds its result to the target type.
        assert_eq!(ops("fn f(x:i64)->i64{i64(i8(x))*1000}"), ["mul.proven"]);
    }

    #[test]
    fn refinement_needs_the_loaded_value() {
        // The comparison reads `i`, then the block expression stores MAX to
        // it before the branch: the edge must not narrow `i`.
        assert_eq!(
            ops("fn f(x:i64)->i64{var i=x;if i<{i=9223372036854775807;5}{i=i+1;}i}"),
            ["add"]
        );
        // A comparison stored in a variable does not narrow either.
        assert_eq!(ops("fn f(x:i64)->i64{let c=x<5;if c{x+1}else{0}}"), ["add"]);
    }

    #[test]
    fn branch_refinement() {
        assert_eq!(ops("fn f(x:i64)->i64{if x<100{x+1}else{0}}"), ["add.proven"]);
        assert_eq!(ops("fn f(x:i64)->i64{if x<100{0}else{x+1}}"), ["add"]);
        assert_eq!(ops("fn f(x:u32)->u32{if x>0{x-1}else{0}}"), ["sub.proven"]);
        assert_eq!(ops("fn f(x:u32)->u32{if x>=0{x-1}else{0}}"), ["sub"]);
        assert_eq!(
            ops("fn f(x:i64)->i64{if x>=0{if x<=1000{x*x}else{0}}else{0}}"),
            ["mul.proven"]
        );
        assert_eq!(ops("fn f(x:i64)->i64{if 100>x{x+1}else{0}}"), ["add.proven"]);
    }

    /// If a proof is ever wrong, the interpreter reports it instead of
    /// trapping or wrapping.
    #[test]
    fn interpreter_catches_a_wrong_proof() {
        let mut m = module("fn main(){var x=9223372036854775807;print(x+1);}");
        m.main = Some(crate::ir::FuncRef(0));
        for b in &mut m.funcs[0].blocks {
            for i in &mut b.insts {
                if let Inst::Binary { op, .. } = i
                    && *op == BinOp::Add
                {
                    *op = BinOp::AddProven;
                }
            }
        }
        let mut out = Vec::new();
        let r = crate::interp::run(&m, crate::interp::Limits::default(), &mut out);
        assert!(
            matches!(r, Err(crate::interp::InterpError::ProofViolated { op, .. }) if op == "add.proven"),
            "{r:?}"
        );
        // The real analysis leaves this addition checked.
        let mut m = module("fn main(){var x=9223372036854775807;print(x+1);}");
        assert_eq!(prove_no_overflow(&mut m), 0);
    }

    #[test]
    fn loops() {
        // Counting down, nested loops, and a `for` loop body.
        assert_eq!(ops("fn f(){var i=100;while i>0{i=i-1;}}"), ["sub.proven"]);
        assert_eq!(
            ops("fn f()->i64{var t=0;for a in 0..1000{for b in 0..1000{t=t+%(a*b);}}t}"),
            ["mul.proven"]
        );
        // The accumulator grows without bound and stays checked.
        assert_eq!(ops("fn f()->i64{var t=0;for a in 0..1000{t=t+a;}t}"), ["add"]);
        // A loop variable stepped by an unknown amount is unbounded below.
        assert_eq!(ops("fn f(d:i64){var i=0;while i<10{i=i+d;}}"), ["add"]);
    }
}
