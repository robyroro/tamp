//! Interval analysis that proves run-time checks cannot fail and marks the
//! checked operations: integer `+ - *` that cannot overflow become
//! `add.proven`, `sub.proven`, `mul.proven`; array accesses whose index is
//! always in bounds and integer conversions whose value always fits get
//! `proven: true`.
//!
//! Native code emits proven operations without their check. The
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

use crate::ir::{
    BinOp, BlockId, CmpOp, Const, Function, Inst, LocalType, Module, Temp, Terminator, Type, UnOp,
};
use std::collections::VecDeque;

/// Interval of mathematical values, `lo <= hi`.
type Iv = (i128, i128);

const WIDEN_AFTER: u32 = 3;
const MAX_STEPS: usize = 200_000;

/// Marks every check that cannot fail as proven. Returns the number of
/// operations marked.
pub fn prove_checks(m: &mut Module) -> usize {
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
        BinOp::Shl | BinOp::Shr => (shift(op, t, a, b), false),
        _ => (full(t), false),
    }
}

/// Interval of `a << b` or `a >> b` on type `t`.
///
/// Amounts outside `0..bits` trap, so only amounts in that range are
/// considered (if there are none, the shift always traps and any interval
/// is sound). For a fixed amount both shifts are monotone in `a`, and for
/// a fixed `a` they are monotone in the amount, so the extremes are at the
/// corners. `>>` is arithmetic on signed types and logical on unsigned
/// ones, which agree on the nonnegative values an unsigned type has. `<<`
/// drops high bits: its corners are exact only if none fall outside `t`.
fn shift(op: BinOp, t: Type, a: Iv, b: Iv) -> Iv {
    let bits = i128::from(t.bits());
    let (s0, s1) = (b.0.max(0), b.1.min(bits - 1));
    if s0 > s1 {
        return full(t);
    }
    let corners = [(a.0, s0), (a.0, s1), (a.1, s0), (a.1, s1)];
    let values: Vec<i128> = if op == BinOp::Shr {
        corners.iter().map(|&(x, s)| x >> s).collect()
    } else {
        // |x| < 2^64 and s < 64, so x * 2^s fits in i128.
        corners.iter().map(|&(x, s)| x * (1i128 << s)).collect()
    };
    let r = (
        *values.iter().min().expect("four"),
        *values.iter().max().expect("four"),
    );
    if within(r, t) { r } else { full(t) }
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
    /// each checked integer `+ - *`, integer-to-integer conversion and array
    /// element access. Returns the state on each outgoing edge that can be
    /// taken.
    fn transfer(&self, b: usize, st: Vec<Iv>, mark: impl FnMut(usize, bool)) -> Vec<(BlockId, Vec<Iv>)> {
        self.run(b, st, mark).0
    }

    /// [`Self::transfer`], also returning the interval of each integer
    /// temporary defined in the block.
    #[allow(clippy::type_complexity)]
    fn run(
        &self,
        b: usize,
        mut st: Vec<Iv>,
        mut mark: impl FnMut(usize, bool),
    ) -> (Vec<(BlockId, Vec<Iv>)>, Vec<Option<Iv>>) {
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
                Inst::Convert { dst, a, .. } => {
                    if let Some(t) = int(*dst) {
                        // Integer targets trap unless the value fits.
                        let r = match (int(*a), iv[a.0 as usize]) {
                            (Some(s), x) => {
                                let x = x.unwrap_or(full(s));
                                mark(i, within(x, t));
                                clamp(x, t)
                            }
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
                Inst::LoadElem {
                    dst, array, index, ..
                } => {
                    mark(i, self.in_bounds(&iv, *array, *index));
                    if let Some(t) = int(*dst) {
                        iv[dst.0 as usize] = Some(full(t));
                    }
                }
                Inst::StoreElem { array, index, .. } => {
                    mark(i, self.in_bounds(&iv, *array, *index));
                }
                Inst::Call { dst: Some(dst), .. } => {
                    if let Some(t) = int(*dst) {
                        iv[dst.0 as usize] = Some(full(t));
                    }
                }
                _ => {}
            }
        }
        let edges = match block.term {
            Terminator::Jump(to) => vec![(to, st)],
            Terminator::Branch { cond, then, els } => match origin[cond.0 as usize] {
                Origin::Cmp(op, a, b) => {
                    let mut out = Vec::new();
                    for (to, op) in [(then, op), (els, negate(op))] {
                        if let Some(s) = self.narrow(&st, &iv, &origin, &last_store, op, a, b) {
                            out.push((to, s));
                        }
                    }
                    out
                }
                _ => vec![(then, st.clone()), (els, st)],
            },
            Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
        };
        (edges, iv)
    }

    /// Whether `index` is always a valid index into `array`.
    fn in_bounds(&self, iv: &[Option<Iv>], array: crate::ir::Local, index: crate::ir::Temp) -> bool {
        let LocalType::Array(_, len) = self.f.local_type(array) else {
            return false;
        };
        let x = iv[index.0 as usize].unwrap_or(full(self.f.temp_type(index)));
        x.0 >= 0 && x.1 < i128::from(len)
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

type Entry = Vec<Option<Vec<Iv>>>;

/// Bounds known for a local at the entry of a block (block, local,
/// interval), from [`running_totals`].
type Caps = Vec<(usize, usize, Iv)>;

impl Analysis<'_> {
    /// Entry state of every reachable block, or `None` if the fixpoint was
    /// not reached within `MAX_STEPS`. `caps` are facts proved separately
    /// (block, local, interval); the local's entry interval at that block
    /// is intersected with them.
    fn fixpoint(&self, heads: &[bool], thresholds: &[i128], caps: &Caps) -> Option<Entry> {
        let f = self.f;
        let init: Vec<Iv> = self.int_local.iter().map(|t| t.map_or((0, 0), full)).collect();
        let n = f.blocks.len();
        let mut entry: Entry = vec![None; n];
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
                return None;
            }
            let st = entry[b].clone().expect("queued blocks are reachable");
            for (to, out) in self.transfer(b, st, |_, _| {}) {
                let to = to.0 as usize;
                let mut new = match &entry[to] {
                    None => out,
                    Some(old) => {
                        let mut j: Vec<Iv> = old.iter().zip(&out).map(|(o, n)| join(*o, *n)).collect();
                        if heads[to] && changes[to] >= WIDEN_AFTER {
                            self.widen(&mut j, old, thresholds);
                        }
                        j
                    }
                };
                for &(cb, l, cap) in caps {
                    if cb == to {
                        let m = (new[l].0.max(cap.0), new[l].1.min(cap.1));
                        // An empty meet means the state cannot occur; any
                        // interval is sound for it.
                        new[l] = if m.0 <= m.1 { m } else { cap };
                    }
                }
                if entry[to].as_ref() == Some(&new) {
                    continue;
                }
                entry[to] = Some(new);
                changes[to] += 1;
                if !queued[to] {
                    queued[to] = true;
                    work.push_back(to);
                }
            }
        }
        Some(entry)
    }

    /// Moves each bound of `j` that grew past `old` to the next threshold,
    /// or to the type's limit.
    fn widen(&self, j: &mut [Iv], old: &[Iv], thresholds: &[i128]) {
        for (l, t) in self.int_local.iter().enumerate() {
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
                    j[l].1 = thresholds[k..].iter().find(|&&c| c <= hi).copied().unwrap_or(hi);
                }
            }
        }
    }
}

/// A store `local = local ± t` found in a block.
struct Increment {
    block: usize,
    local: usize,
    /// The `local ± t` instruction.
    op_at: usize,
    subtract: bool,
    /// `t`.
    step: Temp,
}

/// Finds the stores of the form `store l (op (load l) t)`, where `op` is
/// an integer `+` or `-` of any kind, the load is in the same block with no
/// store to `l` between it and the store, the loaded value is used only
/// by `op`, and `op`'s result only by the store. Returns them, the locals
/// loaded other than by these increments, and the locals stored other than
/// by them.
fn increments(f: &Function, block: usize) -> (Vec<Increment>, Vec<usize>, Vec<usize>) {
    let insts = &f.blocks[block].insts;
    let uses = |t: Temp| {
        insts
            .iter()
            .enumerate()
            .filter(|(_, i)| i.uses().contains(&t))
            .map(|(k, _)| k)
            .collect::<Vec<_>>()
    };
    let def = |t: Temp| insts.iter().position(|i| i.def() == Some(t));
    let mut found = Vec::new();
    let mut matched_loads = Vec::new();
    for (k, inst) in insts.iter().enumerate() {
        let Inst::Store { local, value } = inst else {
            continue;
        };
        let Some(d) = def(*value) else { continue };
        let Inst::Binary { op, a, b, .. } = &insts[d] else {
            continue;
        };
        use BinOp::*;
        let subtract = match op {
            Add | AddWrap | AddProven => false,
            Sub | SubWrap | SubProven => true,
            _ => continue,
        };
        let Some(ld) = def(*a) else { continue };
        if !matches!(&insts[ld], Inst::Load { local: l, .. } if l == local) {
            continue;
        }
        let stored_between = insts[ld + 1..k]
            .iter()
            .any(|i| matches!(i, Inst::Store { local: l, .. } if l == local));
        if stored_between || uses(*a) != [d] || uses(*value) != [k] || *b == *a {
            continue;
        }
        matched_loads.push(ld);
        found.push(Increment {
            block,
            local: local.0 as usize,
            op_at: d,
            subtract,
            step: *b,
        });
    }
    let matched_stores: Vec<usize> = found.iter().map(|i| i.op_at).collect();
    let (mut loads, mut stores) = (Vec::new(), Vec::new());
    for (k, inst) in insts.iter().enumerate() {
        match inst {
            Inst::Load { local, .. } if !matched_loads.contains(&k) => loads.push(local.0 as usize),
            Inst::Store { local, value } if !def(*value).is_some_and(|d| matched_stores.contains(&d)) => {
                stores.push(local.0 as usize)
            }
            _ => {}
        }
    }
    (found, loads, stores)
}

/// Blocks reachable from `from` in one or more steps without entering a
/// block in `avoid`.
fn reach(f: &Function, from: usize, avoid: &[bool]) -> Vec<bool> {
    let mut seen = vec![false; f.blocks.len()];
    let mut stack: Vec<usize> = successors(&f.blocks[from].term);
    while let Some(b) = stack.pop() {
        if avoid[b] || seen[b] {
            continue;
        }
        seen[b] = true;
        stack.extend(successors(&f.blocks[b].term));
    }
    seen
}

/// Bounds on running totals: locals that a loop changes only by adding or
/// subtracting a bounded step, at most once per iteration at each place.
///
/// A loop is the set of blocks on a cycle through its head `h`. Its
/// counter is a local that the loop changes only by adding a positive
/// constant without wrapping, on every path around the loop, so it grows
/// on every cycle through `h`. A running total `s` that is otherwise not
/// read or written in the loop changes at places that are on no cycle
/// avoiding `h`; between two runs of such a place the counter has grown
/// by at least its smallest step `c`, so a place whose block sees the
/// counter in `lo..=hi` runs at most `(hi - lo) / c + 1` times. The step intervals do not depend on `s`, because
/// nothing else in the loop reads it.
///
/// Returns the bounds, and the increments (block, instruction) whose
/// result is proven to fit: each result is one of the values bounded.
fn running_totals(a: &Analysis, heads: &[bool], entry: &Entry) -> (Caps, Vec<(usize, usize)>) {
    let f = a.f;
    let n = f.blocks.len();
    let none = vec![false; n];
    let mut caps = Vec::new();
    let mut direct = Vec::new();
    for h in (0..n).filter(|&h| heads[h]) {
        if entry[h].is_none() {
            continue;
        }
        let from_h = reach(f, h, &none);
        let in_loop: Vec<bool> = (0..n)
            .map(|b| (b == h || from_h[b]) && reach(f, b, &none)[h])
            .collect();
        // The loop must be entered only through `h`: no other block of it
        // is reachable from the function's entry without passing `h`.
        let mut only_h = vec![false; n];
        only_h[h] = true;
        let before = reach(f, 0, &only_h);
        if h == 0 || (0..n).any(|b| b != h && in_loop[b] && (b == 0 || before[b])) {
            continue;
        }
        // Increments in the loop, the intervals of their steps, and the
        // locals touched in any other way.
        let mut incs = Vec::new();
        let mut other = vec![false; f.locals.len()];
        let mut stored = vec![false; f.locals.len()];
        for b in (0..n).filter(|&b| in_loop[b]) {
            let (found, loads, stores) = increments(f, b);
            for &l in loads.iter().chain(&stores) {
                other[l] = true;
            }
            for l in stores {
                stored[l] = true;
            }
            // Unreachable blocks never run.
            let Some(st) = &entry[b] else { continue };
            let (_, iv) = a.run(b, st.clone(), |_, _| {});
            for inc in found {
                let t = f.temp_type(inc.step);
                let step = iv[inc.step.0 as usize].unwrap_or(full(t));
                let Inst::Binary { a: x, .. } = &f.blocks[b].insts[inc.op_at] else {
                    unreachable!()
                };
                let start = iv[x.0 as usize].unwrap_or(full(t));
                incs.push((inc, step, start));
            }
        }
        // The counter: all its changes add a positive constant without
        // wrapping, and every cycle through `h` passes one of them.
        let counter = (0..f.locals.len()).find(|&l| {
            let Some(t) = a.int_local[l] else { return false };
            let mine: Vec<_> = incs.iter().filter(|(i, ..)| i.local == l).collect();
            if mine.is_empty() || stored[l] {
                return false;
            }
            let ok = mine.iter().all(|(i, step, start)| {
                !i.subtract
                    && step.0 == step.1
                    && step.0 >= 1
                    && exact(BinOp::Add, *start, *step).is_some_and(|r| within(r, t))
            });
            let mut blocked = vec![false; n];
            for (i, ..) in &mine {
                blocked[i.block] = true;
            }
            // An increment in `h` itself is on every cycle through `h`
            // (as in a rotated loop, whose head is its whole body).
            ok && (blocked[h] || !reach_avoiding(f, h, &in_loop, &blocked))
        });
        let Some(c) = counter else { continue };
        // Every cycle through `h` adds at least the smallest step.
        let min_step = incs
            .iter()
            .filter(|(i, ..)| i.local == c)
            .map(|(_, step, _)| step.0)
            .min()
            .expect("a counter has increments");
        // Values of each local on the edges into `h` from outside the loop.
        let mut outside: Option<Vec<Iv>> = None;
        for p in (0..n).filter(|&p| !in_loop[p]) {
            let Some(st) = &entry[p] else { continue };
            for (to, out) in a.transfer(p, st.clone(), |_, _| {}) {
                if to.0 as usize == h {
                    outside = Some(match outside {
                        None => out,
                        Some(o) => o.iter().zip(&out).map(|(x, y)| join(*x, *y)).collect(),
                    });
                }
            }
        }
        let Some(outside) = outside else { continue };
        for s in 0..f.locals.len() {
            let Some(t) = a.int_local[s] else { continue };
            if s == c || other[s] {
                continue;
            }
            let mine: Vec<_> = incs.iter().filter(|(i, ..)| i.local == s).collect();
            if mine.is_empty() {
                continue;
            }
            // Each place changes `s` at most once per entry of `h`: it is
            // not on a cycle that avoids `h`.
            let mut not_h = vec![false; n];
            not_h[h] = true;
            if mine.iter().any(|(i, ..)| reach(f, i.block, &not_h)[i.block]) {
                continue;
            }
            // Between two runs of a block, control passes `h` and so a
            // counter increment: the counter's value at the block's entry
            // grows by at least `min_step` from run to run, which bounds
            // the number of runs.
            let bound = (|| {
                let (mut lo, mut hi) = outside[s];
                for (i, step, _) in &mine {
                    let (clo, chi) = entry[i.block].as_ref()?[c];
                    let runs = (chi.checked_sub(clo)? / min_step).checked_add(1)?;
                    let d = if i.subtract { (-step.1, -step.0) } else { *step };
                    lo = lo.checked_add(runs.checked_mul(d.0.min(0))?)?;
                    hi = hi.checked_add(runs.checked_mul(d.1.max(0))?)?;
                }
                Some((lo, hi))
            })();
            // At every point in the loop, `s` is its value on entry plus
            // at most that many steps from each place, so the bound holds
            // at the entry of every block of the loop.
            if let Some(b) = bound
                && within(b, t)
            {
                caps.extend((0..n).filter(|&blk| in_loop[blk]).map(|blk| (blk, s, b)));
                direct.extend(mine.iter().map(|(i, ..)| (i.block, i.op_at)));
            }
        }
    }
    (caps, direct)
}

/// Whether `h` can reach itself inside the loop without entering a
/// `blocked` block.
fn reach_avoiding(f: &Function, h: usize, in_loop: &[bool], blocked: &[bool]) -> bool {
    let avoid: Vec<bool> = (0..f.blocks.len()).map(|b| !in_loop[b] || blocked[b]).collect();
    let mut seen = vec![false; f.blocks.len()];
    let mut stack: Vec<usize> = successors(&f.blocks[h].term);
    while let Some(b) = stack.pop() {
        if b == h {
            return true;
        }
        if avoid[b] || seen[b] {
            continue;
        }
        seen[b] = true;
        stack.extend(successors(&f.blocks[b].term));
    }
    false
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
    let Some(mut entry) = a.fixpoint(&heads, &thresholds, &Vec::new()) else {
        return 0;
    };
    let (caps, direct) = running_totals(&a, &heads, &entry);
    if !caps.is_empty()
        && let Some(e) = a.fixpoint(&heads, &thresholds, &caps)
    {
        entry = e;
    }
    let mut proven = direct;
    for (b, st) in entry.iter().enumerate() {
        if let Some(st) = st {
            a.transfer(b, st.clone(), |i, p| {
                if p {
                    proven.push((b, i));
                }
            });
        }
    }
    proven.sort_unstable();
    proven.dedup();
    let mut marked = 0;
    for &(b, i) in &proven {
        match &mut f.blocks[b].insts[i] {
            Inst::Binary { op, .. } => {
                let p = match *op {
                    BinOp::Add => BinOp::AddProven,
                    BinOp::Sub => BinOp::SubProven,
                    BinOp::Mul => BinOp::MulProven,
                    _ => continue,
                };
                *op = p;
                marked += 1;
            }
            Inst::Convert { proven, .. } | Inst::LoadElem { proven, .. } | Inst::StoreElem { proven, .. } => {
                *proven = true;
                marked += 1;
            }
            _ => {}
        }
    }
    marked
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

    /// Names of the arithmetic operations in `f`, in block order. Every
    /// case is also analysed with its loops rotated, which must prove the
    /// same operations (none of these loop conditions has arithmetic, so
    /// the rotated copies add none to the list).
    fn ops(src: &str) -> Vec<&'static str> {
        let plain = ops_of(module(src));
        let mut m = module(src);
        crate::loops::rotate_loops(&mut m);
        assert_eq!(ops_of(m), plain, "rotated loops prove differently: {src}");
        plain
    }

    fn ops_of(mut m: Module) -> Vec<&'static str> {
        prove_checks(&mut m);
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
        // The total stays below 2e8 * 1000003, so it is proven too.
        assert_eq!(v, ["mul.proven", "add.proven", "add.proven"]);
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
        assert_eq!(prove_checks(&mut m), 0);
    }

    /// `(kind, proven)` for each array access and integer conversion.
    fn accesses(src: &str) -> Vec<(&'static str, bool)> {
        let mut m = module(src);
        prove_checks(&mut m);
        crate::verify::verify_module(&m).expect("still valid");
        let mut v = Vec::new();
        for f in &m.funcs {
            for b in &f.blocks {
                for i in &b.insts {
                    match i {
                        Inst::LoadElem { proven, .. } => v.push(("load", *proven)),
                        Inst::StoreElem { proven, .. } => v.push(("store", *proven)),
                        Inst::Convert { a, dst, proven }
                            if f.temp_type(*a).is_int() && f.temp_type(*dst).is_int() =>
                        {
                            v.push(("convert", *proven))
                        }
                        _ => {}
                    }
                }
            }
        }
        v
    }

    #[test]
    fn array_bounds() {
        assert_eq!(
            accesses("fn f()->i64{var a=[0;10];var t=0;for i in 0..10{a[i]=i;t=t+%a[i];}t}"),
            [("store", true), ("load", true)]
        );
        // One past the end, a parameter, and a possibly negative index.
        assert_eq!(
            accesses("fn f(){var a=[0;10];var i=0;while i<=10{a[i]=1;i=i+1;}}"),
            [("store", false)]
        );
        assert_eq!(accesses("fn f(a:[i64;4],i:i64)->i64{a[i]}"), [("load", false)]);
        assert_eq!(
            accesses("fn f(x:i64)->i64{let a=[1;4];if x<4{a[x]}else{0}}"),
            [("load", false)]
        );
        assert_eq!(
            accesses("fn f(x:i64)->i64{let a=[1;4];if x<4{if x>=0{a[x]}else{0}}else{0}}"),
            [("load", true)]
        );
        // An unsigned index needs only the upper bound.
        assert_eq!(accesses("fn f(x:u8)->i64{let a=[1;256];a[x]}"), [("load", true)]);
        assert_eq!(
            accesses("fn f(x:u16)->i64{let a=[1;256];a[x]}"),
            [("load", false)]
        );
    }

    #[test]
    fn shifts() {
        // A right shift by a constant bounds the result.
        assert_eq!(accesses("fn f(x:u64)->u8{u8(x>>56)}"), [("convert", true)]);
        assert_eq!(accesses("fn f(x:u64)->u8{u8(x>>55)}"), [("convert", false)]);
        assert_eq!(accesses("fn f(x:i64)->i8{i8(x>>56)}"), [("convert", true)]);
        assert_eq!(accesses("fn f(x:i64)->i8{i8(x>>55)}"), [("convert", false)]);
        assert_eq!(
            accesses("fn f(k:u64)->i64{let t=[0;8192];t[(k*%11400714819323198485)>>51]}"),
            [("load", true)]
        );
        assert_eq!(
            accesses("fn f(k:u64)->i64{let t=[0;8192];t[(k*%11400714819323198485)>>50]}"),
            [("load", false)]
        );
        // An unknown amount: the smallest one gives the largest result.
        assert_eq!(
            accesses("fn f(x:u64,s:u64)->u8{if s>=56{u8(x>>s)}else{0}}"),
            [("convert", true)]
        );
        assert_eq!(accesses("fn f(x:u64,s:u64)->u8{u8(x>>s)}"), [("convert", false)]);
        // A left shift is bounded only when no bits can be lost. (The
        // first conversion in each widens and is always proven.)
        assert_eq!(
            accesses("fn f(x:u8)->u16{u16(u64(x)<<8)}"),
            [("convert", true), ("convert", true)]
        );
        assert_eq!(
            accesses("fn f(x:u8)->u16{u16(u64(x)<<9)}"),
            [("convert", true), ("convert", false)]
        );
        assert_eq!(accesses("fn f(x:u64)->u16{u16(x<<8)}"), [("convert", false)]);
        assert_eq!(
            accesses("fn f(x:i8)->i16{i16(i64(x)<<8)}"),
            [("convert", true), ("convert", true)]
        );
        assert_eq!(
            accesses("fn f(x:i8)->i16{i16(i64(x)<<9)}"),
            [("convert", true), ("convert", false)]
        );
    }

    #[test]
    fn conversions() {
        assert_eq!(accesses("fn f(x:i64)->i32{i32(x%100)}"), [("convert", true)]);
        assert_eq!(accesses("fn f(x:i64)->i32{i32(x)}"), [("convert", false)]);
        assert_eq!(accesses("fn f(x:i8)->u8{u8(x)}"), [("convert", false)]);
        assert_eq!(
            accesses("fn f(x:i8)->u8{if x>=0{u8(x)}else{0}}"),
            [("convert", true)]
        );
        assert_eq!(accesses("fn f(x:u8)->i8{i8(x)}"), [("convert", false)]);
        assert_eq!(
            accesses("fn f(x:u8)->i8{if x<128{i8(x)}else{0}}"),
            [("convert", true)]
        );
    }

    #[test]
    fn running_totals() {
        // 10 steps of at most 10^17 fit; 10 steps of 10^18 do not.
        assert_eq!(
            ops("fn f()->i64{var s=0;for i in 0..10{s=s+100000000000000000;}s}"),
            ["add.proven"]
        );
        assert_eq!(
            ops("fn f()->i64{var s=0;for i in 0..10{s=s+1000000000000000000;}s}"),
            ["add"]
        );
        // Exactly to the limit of i8, and one past it.
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;for i in 0..127{s=s+1;}s}"),
            ["add.proven"]
        );
        assert_eq!(ops("fn f()->i8{var s:i8=0;for i in 0..128{s=s+1;}s}"), ["add"]);
        // Subtracting, and a step bounded by a branch.
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;for i in 0..128{s=s-1;}s}"),
            ["sub.proven"]
        );
        assert_eq!(
            ops("fn f(x:i64)->i64{var s=0;for i in 0..1000{if x<1000{if x>0{s=s+x;}}}s}"),
            ["add.proven"]
        );
        // Unknown step, the total read in the loop, reset in the loop,
        // or used as its own step.
        assert_eq!(ops("fn f(x:i64)->i64{var s=0;for i in 0..10{s=s+x;}s}"), ["add"]);
        assert_eq!(
            ops("fn f()->i64{var s=0;for i in 0..10{s=s+1;print(s);}s}"),
            ["add"]
        );
        assert_eq!(
            ops("fn f()->i64{var s=0;for i in 0..10{s=s+1;if i==5{s=9223372036854775807;}}s}"),
            ["add"]
        );
        assert_eq!(ops("fn f()->i64{var s=1;for i in 0..10{s=s+s;}s}"), ["add"]);
        // Two increments per iteration are both counted.
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;for i in 0..63{s=s+1;s=s+1;}s}"),
            ["add.proven", "add.proven"]
        );
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;for i in 0..64{s=s+1;s=s+1;}s}"),
            ["add", "add"]
        );
        // An inner loop runs the increment many times per outer iteration.
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;for i in 0..2{for j in 0..100{s=s+1;}}s}"),
            ["add"]
        );
    }

    #[test]
    fn loop_counters() {
        // A counter that can go back down bounds nothing.
        assert_eq!(
            ops("fn f(c:bool)->i8{var s:i8=0;var i=0;while i<10{i=i+1;if c{i=i-1;}s=s+1;}s}"),
            ["add.proven", "sub.proven", "add"]
        );
        // A counter that may wrap around bounds nothing.
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;var i:u8=250;while i!=5{i=i+%1;s=s+1;}s}"),
            ["add"]
        );
        // A counter stepping by 3 runs the body at most 43 times here
        // (0, 3, ..., 126): 2 * 43 = 86 fits, 2 * 64 = 128 would not.
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;var i=0;while i<128{s=s+2;i=i+3;}s}"),
            ["add.proven", "add.proven"]
        );
        assert_eq!(
            ops("fn f()->i8{var s:i8=0;var i=0;while i<128{s=s+2;i=i+2;}s}"),
            ["add", "add.proven"]
        );
        // A counter stepped by an unknown amount bounds nothing.
        assert_eq!(
            ops("fn f(d:i64)->i8{var s:i8=0;var i=0;while i<10{if d>0{i=i+d;}s=s+1;}s}"),
            ["add", "add"]
        );
        // A path around the loop that skips the counter bounds nothing.
        assert_eq!(
            ops("fn f(c:bool)->i8{var s:i8=0;var i=0;while i<10{if c{i=i+1;}s=s+1;}s}"),
            ["add.proven", "add"]
        );
    }

    #[test]
    fn interpreter_catches_a_wrong_bounds_proof() {
        let mut m = module("fn main(){var a=[0;4];var i=4;a[i]=1;}");
        m.main = Some(crate::ir::FuncRef(0));
        for b in &mut m.funcs[0].blocks {
            for i in &mut b.insts {
                if let Inst::StoreElem { index, proven, .. } = i
                    && index.0 > 0
                {
                    *proven = true;
                }
            }
        }
        let mut out = Vec::new();
        let r = crate::interp::run(&m, crate::interp::Limits::default(), &mut out);
        assert!(
            matches!(r, Err(crate::interp::InterpError::ProofViolated { op, .. }) if op == "store.elem.proven"),
            "{r:?}"
        );
    }

    #[test]
    fn loops() {
        // Counting down, nested loops, and a `for` loop body.
        assert_eq!(ops("fn f(){var i=100;while i>0{i=i-1;}}"), ["sub.proven"]);
        assert_eq!(
            ops("fn f()->i64{var t=0;for a in 0..1000{for b in 0..1000{t=t+%(a*b);}}t}"),
            ["mul.proven"]
        );
        // A running total bounded by the trip count is proven; one that
        // can grow without bound is not.
        assert_eq!(
            ops("fn f()->i64{var t=0;for a in 0..1000{t=t+a;}t}"),
            ["add.proven"]
        );
        assert_eq!(ops("fn f(n:i64)->i64{var t=0;for a in 0..n{t=t+a;}t}"), ["add"]);
        // A loop variable stepped by an unknown amount is unbounded below.
        assert_eq!(ops("fn f(d:i64){var i=0;while i<10{i=i+d;}}"), ["add"]);
    }
}
