//! Lowering from the typed HIR to IR.
//!
//! The input must be a HIR program produced without errors. Expressions are
//! evaluated left to right. Array-valued expressions are always evaluated into
//! a fresh local before being copied into their destination, so an assignment
//! such as `a=[a[1],a[0]]` reads the old value of `a` throughout.

use crate::ir::*;
use tamp_sema::hir::{self, ExprKind};
use tamp_sema::types::{FloatTy, IntTy, Ty};

pub fn lower_program(p: &hir::Program) -> Module {
    let funcs = p.funcs.iter().map(lower_function).collect();
    Module {
        funcs,
        main: p.main.map(|f| FuncRef(f.0)),
    }
}

fn scalar(ty: &Ty) -> Type {
    match ty {
        Ty::Int(i) => match i {
            IntTy::I8 => Type::I8,
            IntTy::I16 => Type::I16,
            IntTy::I32 => Type::I32,
            IntTy::I64 => Type::I64,
            IntTy::U8 => Type::U8,
            IntTy::U16 => Type::U16,
            IntTy::U32 => Type::U32,
            IntTy::U64 => Type::U64,
        },
        Ty::Float(FloatTy::F32) => Type::F32,
        Ty::Float(FloatTy::F64) => Type::F64,
        Ty::Bool => Type::Bool,
        other => panic!("not a scalar type: {other}"),
    }
}

fn local_type(ty: &Ty) -> LocalType {
    match ty {
        Ty::Array(e, n) => LocalType::Array(scalar(e), *n),
        t => LocalType::Scalar(scalar(t)),
    }
}

fn ret_type(ty: &Ty) -> Option<Type> {
    match ty {
        Ty::Unit | Ty::Never => None,
        t => Some(scalar(t)),
    }
}

struct Builder<'a> {
    hf: &'a hir::Func,
    locals: Vec<LocalType>,
    temps: Vec<Type>,
    blocks: Vec<(Vec<Inst>, Option<Terminator>)>,
    cur: usize,
    /// `(continue target, break target)` of enclosing loops.
    loops: Vec<(BlockId, BlockId)>,
}

fn lower_function(hf: &hir::Func) -> Function {
    let mut b = Builder {
        hf,
        locals: hf.locals.iter().map(|l| local_type(&l.ty)).collect(),
        temps: Vec::new(),
        blocks: vec![(Vec::new(), None)],
        cur: 0,
        loops: Vec::new(),
    };
    let v = b.block(&hf.body);
    match ret_type(&hf.ret) {
        Some(_) if hf.body.ty == Ty::Never => b.terminate(Terminator::Unreachable),
        Some(_) => b.terminate(Terminator::Return(Some(v.expect("typed body yields a value")))),
        None if hf.body.ty == Ty::Never => b.terminate(Terminator::Unreachable),
        None => b.terminate(Terminator::Return(None)),
    }
    let blocks = b
        .blocks
        .into_iter()
        .map(|(insts, term)| Block {
            insts,
            term: term.unwrap_or(Terminator::Unreachable),
        })
        .collect();
    let mut f = Function {
        name: hf.name.clone(),
        param_count: hf.params.len() as u32,
        ret: ret_type(&hf.ret),
        locals: b.locals,
        temps: b.temps,
        blocks,
    };
    remove_unreachable_blocks(&mut f);
    localize_temps(&mut f);
    f
}

impl Builder<'_> {
    fn temp(&mut self, ty: Type) -> Temp {
        self.temps.push(ty);
        Temp(self.temps.len() as u32 - 1)
    }

    fn new_local(&mut self, ty: LocalType) -> Local {
        self.locals.push(ty);
        Local(self.locals.len() as u32 - 1)
    }

    fn new_block(&mut self) -> BlockId {
        self.blocks.push((Vec::new(), None));
        BlockId(self.blocks.len() as u32 - 1)
    }

    fn switch(&mut self, b: BlockId) {
        self.cur = b.0 as usize;
    }

    fn emit(&mut self, i: Inst) {
        self.blocks[self.cur].0.push(i);
    }

    /// Ends the current block. If it was already ended (code after a
    /// diverging expression), the new terminator is dropped: the code is
    /// unreachable.
    fn terminate(&mut self, t: Terminator) {
        let slot = &mut self.blocks[self.cur].1;
        if slot.is_none() {
            *slot = Some(t);
        }
    }

    /// Ends the current block and continues in a fresh block that has no
    /// predecessors, used after `return`, `break` and `continue`.
    fn diverge(&mut self, t: Terminator) {
        self.terminate(t);
        let dead = self.new_block();
        self.switch(dead);
    }

    fn local(&self, id: hir::LocalId) -> Local {
        Local(id.0)
    }

    fn constant(&mut self, value: Const) -> Temp {
        let dst = self.temp(value.ty());
        self.emit(Inst::Const { dst, value });
        dst
    }

    fn block(&mut self, b: &hir::Block) -> Option<Temp> {
        for s in &b.stmts {
            self.stmt(s);
        }
        match &b.tail {
            Some(t) => self.expr(t),
            None => None,
        }
    }

    fn stmt(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let { local, init } => {
                let l = self.local(*local);
                if matches!(init.ty, Ty::Array(..)) {
                    self.array_into(init, l);
                } else if let Some(v) = self.expr(init) {
                    self.emit(Inst::Store { local: l, value: v });
                }
            }
            hir::Stmt::Assign { place, value } => match place {
                hir::Place::Local(id) => {
                    let l = self.local(*id);
                    if let Ty::Array(..) = value.ty {
                        let src = self.array_operand(value);
                        self.emit(Inst::CopyArray { dst: l, src });
                    } else if let Some(v) = self.expr(value) {
                        self.emit(Inst::Store { local: l, value: v });
                    }
                }
                hir::Place::Elem { array, index } => {
                    let arr = self.local(*array);
                    let Some(i) = self.expr(index) else { return };
                    let Some(v) = self.expr(value) else { return };
                    self.emit(Inst::StoreElem {
                        array: arr,
                        index: i,
                        value: v,
                        proven: false,
                    });
                }
            },
            hir::Stmt::Expr(e) => {
                if matches!(e.ty, Ty::Array(..)) {
                    // Evaluated for effects only; materialize and drop.
                    self.array_operand(e);
                } else {
                    self.expr(e);
                }
            }
        }
    }

    /// Returns a local holding the value of an array expression. A local
    /// variable is returned as is (callers only read it); anything else is
    /// evaluated into a fresh local.
    fn array_operand(&mut self, e: &hir::Expr) -> Local {
        if let ExprKind::Local(id) = e.kind {
            return self.local(id);
        }
        let l = self.new_local(local_type(&e.ty));
        self.array_into(e, l);
        l
    }

    /// Evaluates an array expression into `dst`, which must be a fresh local
    /// (not read by `e`).
    fn array_into(&mut self, e: &hir::Expr, dst: Local) {
        match &e.kind {
            ExprKind::Local(id) => {
                let src = self.local(*id);
                self.emit(Inst::CopyArray { dst, src });
            }
            ExprKind::ArrayList(items) => {
                for (i, it) in items.iter().enumerate() {
                    let Some(v) = self.expr(it) else { return };
                    let idx = self.constant(Const::Int(Type::I64, i as i128));
                    self.emit(Inst::StoreElem {
                        array: dst,
                        index: idx,
                        value: v,
                        proven: false,
                    });
                }
            }
            ExprKind::ArrayRepeat { value, .. } => {
                if let Some(v) = self.expr(value) {
                    self.emit(Inst::FillArray { array: dst, value: v });
                }
            }
            ExprKind::Block(b) => {
                for s in &b.stmts {
                    self.stmt(s);
                }
                if let Some(t) = &b.tail {
                    self.array_into(t, dst);
                }
            }
            ExprKind::If { cond, then, els } => {
                let Some(c) = self.expr(cond) else { return };
                let (tb, eb, join) = (self.new_block(), self.new_block(), self.new_block());
                self.terminate(Terminator::Branch {
                    cond: c,
                    then: tb,
                    els: eb,
                });
                self.switch(tb);
                for s in &then.stmts {
                    self.stmt(s);
                }
                if let Some(t) = &then.tail {
                    self.array_into(t, dst);
                }
                self.terminate(Terminator::Jump(join));
                self.switch(eb);
                if let Some(e) = els {
                    self.array_into(e, dst);
                }
                self.terminate(Terminator::Jump(join));
                self.switch(join);
            }
            // Diverging expressions typed as arrays by coercion.
            _ => {
                self.expr(e);
            }
        }
    }

    /// Lowers a scalar, unit or never-typed expression. Returns the temporary
    /// holding its value, or `None` for unit and never-typed expressions.
    fn expr(&mut self, e: &hir::Expr) -> Option<Temp> {
        match &e.kind {
            ExprKind::Int(v) => Some(self.constant(Const::Int(scalar(&e.ty), *v))),
            ExprKind::Float(v) => Some(match e.ty {
                Ty::Float(FloatTy::F32) => self.constant(Const::F32(*v as f32)),
                _ => self.constant(Const::F64(*v)),
            }),
            ExprKind::Bool(b) => Some(self.constant(Const::Bool(*b))),
            ExprKind::Local(id) => {
                let local = self.local(*id);
                let dst = self.temp(scalar(&e.ty));
                self.emit(Inst::Load { dst, local });
                Some(dst)
            }
            ExprKind::Neg(x) | ExprKind::Not(x) => {
                let a = self.expr(x)?;
                let op = if matches!(e.kind, ExprKind::Neg(_)) {
                    UnOp::Neg
                } else {
                    UnOp::Not
                };
                let dst = self.temp(scalar(&e.ty));
                self.emit(Inst::Unary { dst, op, a });
                Some(dst)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let a = self.expr(lhs)?;
                let b = self.expr(rhs)?;
                let dst = self.temp(scalar(&e.ty));
                let op = match op {
                    hir::BinOp::Add => BinOp::Add,
                    hir::BinOp::Sub => BinOp::Sub,
                    hir::BinOp::Mul => BinOp::Mul,
                    hir::BinOp::Div => BinOp::Div,
                    hir::BinOp::Rem => BinOp::Rem,
                    hir::BinOp::AddWrap => BinOp::AddWrap,
                    hir::BinOp::SubWrap => BinOp::SubWrap,
                    hir::BinOp::MulWrap => BinOp::MulWrap,
                    hir::BinOp::BitAnd => BinOp::And,
                    hir::BinOp::BitOr => BinOp::Or,
                    hir::BinOp::BitXor => BinOp::Xor,
                    hir::BinOp::Shl => BinOp::Shl,
                    hir::BinOp::Shr => BinOp::Shr,
                };
                self.emit(Inst::Binary { dst, op, a, b });
                Some(dst)
            }
            ExprKind::Compare { op, lhs, rhs } => {
                let a = self.expr(lhs)?;
                let b = self.expr(rhs)?;
                let dst = self.temp(Type::Bool);
                let op = match op {
                    hir::CmpOp::Eq => CmpOp::Eq,
                    hir::CmpOp::Ne => CmpOp::Ne,
                    hir::CmpOp::Lt => CmpOp::Lt,
                    hir::CmpOp::Le => CmpOp::Le,
                    hir::CmpOp::Gt => CmpOp::Gt,
                    hir::CmpOp::Ge => CmpOp::Ge,
                };
                self.emit(Inst::Cmp { dst, op, a, b });
                Some(dst)
            }
            ExprKind::And(l, r) | ExprKind::Or(l, r) => {
                let is_and = matches!(e.kind, ExprKind::And(..));
                let res = self.new_local(LocalType::Scalar(Type::Bool));
                let a = self.expr(l)?;
                self.emit(Inst::Store { local: res, value: a });
                let (rhs_b, join) = (self.new_block(), self.new_block());
                let (then, els) = if is_and { (rhs_b, join) } else { (join, rhs_b) };
                self.terminate(Terminator::Branch { cond: a, then, els });
                self.switch(rhs_b);
                if let Some(b) = self.expr(r) {
                    self.emit(Inst::Store { local: res, value: b });
                }
                self.terminate(Terminator::Jump(join));
                self.switch(join);
                let dst = self.temp(Type::Bool);
                self.emit(Inst::Load { dst, local: res });
                Some(dst)
            }
            ExprKind::Call { func, args } => {
                let mut out = Vec::new();
                for a in args {
                    if matches!(a.ty, Ty::Array(..)) {
                        out.push(Arg::Array(self.array_operand(a)));
                    } else {
                        out.push(Arg::Temp(self.expr(a)?));
                    }
                }
                if e.ty == Ty::Never {
                    // An argument diverged; the call is never made.
                    return None;
                }
                let dst = ret_type(&e.ty).map(|t| self.temp(t));
                self.emit(Inst::Call {
                    dst,
                    func: FuncRef(func.0),
                    args: out,
                });
                dst
            }
            ExprKind::Convert(x) => {
                let a = self.expr(x)?;
                let dst = self.temp(scalar(&e.ty));
                self.emit(Inst::Convert {
                    dst,
                    a,
                    proven: false,
                });
                Some(dst)
            }
            ExprKind::Print(x) => {
                let value = self.expr(x)?;
                self.emit(Inst::Print { value });
                None
            }
            ExprKind::Index { base, index } => {
                let array = self.array_operand(base);
                let i = self.expr(index)?;
                let dst = self.temp(scalar(&e.ty));
                self.emit(Inst::LoadElem {
                    dst,
                    array,
                    index: i,
                    proven: false,
                });
                Some(dst)
            }
            ExprKind::ArrayList(_) | ExprKind::ArrayRepeat { .. } => {
                // Only reachable through array-typed contexts, which are
                // routed to `array_into`.
                self.array_operand(e);
                None
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::If { cond, then, els } => {
                let c = self.expr(cond)?;
                let res = ret_type(&e.ty).map(|t| self.new_local(LocalType::Scalar(t)));
                let (tb, join) = (self.new_block(), self.new_block());
                let eb = if els.is_some() { self.new_block() } else { join };
                self.terminate(Terminator::Branch {
                    cond: c,
                    then: tb,
                    els: eb,
                });
                self.switch(tb);
                let tv = self.block(then);
                if let (Some(r), Some(v)) = (res, tv) {
                    self.emit(Inst::Store { local: r, value: v });
                }
                self.terminate(Terminator::Jump(join));
                if let Some(x) = els {
                    self.switch(eb);
                    let ev = self.expr(x);
                    if let (Some(r), Some(v)) = (res, ev) {
                        self.emit(Inst::Store { local: r, value: v });
                    }
                    self.terminate(Terminator::Jump(join));
                }
                self.switch(join);
                let r = res?;
                let dst = self.temp(self.locals[r.0 as usize].scalar());
                self.emit(Inst::Load { dst, local: r });
                Some(dst)
            }
            ExprKind::While { cond, body } => {
                let (header, body_b, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.terminate(Terminator::Jump(header));
                self.switch(header);
                if let Some(c) = self.expr(cond) {
                    self.terminate(Terminator::Branch {
                        cond: c,
                        then: body_b,
                        els: exit,
                    });
                }
                self.switch(body_b);
                self.loops.push((header, exit));
                self.block(body);
                self.loops.pop();
                self.terminate(Terminator::Jump(header));
                self.switch(exit);
                None
            }
            ExprKind::For {
                var,
                ty,
                start,
                end,
                body,
            } => {
                let t = scalar(&Ty::Int(*ty));
                let i = self.local(*var);
                let hi = self.new_local(LocalType::Scalar(t));
                let s = self.expr(start)?;
                let en = self.expr(end)?;
                self.emit(Inst::Store { local: i, value: s });
                self.emit(Inst::Store { local: hi, value: en });
                let (header, body_b, latch, exit) = (
                    self.new_block(),
                    self.new_block(),
                    self.new_block(),
                    self.new_block(),
                );
                self.terminate(Terminator::Jump(header));
                self.switch(header);
                let (iv, hv, c) = (self.temp(t), self.temp(t), self.temp(Type::Bool));
                self.emit(Inst::Load { dst: iv, local: i });
                self.emit(Inst::Load { dst: hv, local: hi });
                self.emit(Inst::Cmp {
                    dst: c,
                    op: CmpOp::Lt,
                    a: iv,
                    b: hv,
                });
                self.terminate(Terminator::Branch {
                    cond: c,
                    then: body_b,
                    els: exit,
                });
                self.switch(body_b);
                self.loops.push((latch, exit));
                self.block(body);
                self.loops.pop();
                self.terminate(Terminator::Jump(latch));
                self.switch(latch);
                // i < hi <= MAX, so the increment cannot overflow.
                let (cur, one, next) = (self.temp(t), self.temp(t), self.temp(t));
                self.emit(Inst::Load { dst: cur, local: i });
                self.emit(Inst::Const {
                    dst: one,
                    value: Const::Int(t, 1),
                });
                self.emit(Inst::Binary {
                    dst: next,
                    op: BinOp::AddWrap,
                    a: cur,
                    b: one,
                });
                self.emit(Inst::Store {
                    local: i,
                    value: next,
                });
                self.terminate(Terminator::Jump(header));
                self.switch(exit);
                None
            }
            ExprKind::Return(v) => {
                let t = match v {
                    Some(v) => Some(self.expr(v)?),
                    None => None,
                };
                // `return` of a unit-typed expression returns nothing.
                let t = if ret_type(&self.hf.ret).is_some() { t } else { None };
                self.diverge(Terminator::Return(t));
                None
            }
            ExprKind::Break => {
                let (_, brk) = *self.loops.last().expect("checked: break inside loop");
                self.diverge(Terminator::Jump(brk));
                None
            }
            ExprKind::Continue => {
                let (cont, _) = *self.loops.last().expect("checked: continue inside loop");
                self.diverge(Terminator::Jump(cont));
                None
            }
        }
    }
}

impl LocalType {
    fn scalar(self) -> Type {
        match self {
            LocalType::Scalar(t) => t,
            LocalType::Array(..) => panic!("array local used as scalar"),
        }
    }
}

/// Removes blocks unreachable from the entry block and renumbers the rest in
/// their original order.
pub fn remove_unreachable_blocks(f: &mut Function) {
    let n = f.blocks.len();
    let mut seen = vec![false; n];
    let mut stack = vec![0usize];
    while let Some(b) = stack.pop() {
        if std::mem::replace(&mut seen[b], true) {
            continue;
        }
        match &f.blocks[b].term {
            Terminator::Jump(t) => stack.push(t.0 as usize),
            Terminator::Branch { then, els, .. } => {
                stack.push(then.0 as usize);
                stack.push(els.0 as usize);
            }
            Terminator::Return(_) | Terminator::Unreachable => {}
        }
    }
    let mut remap = vec![u32::MAX; n];
    let mut next = 0;
    for (i, s) in seen.iter().enumerate() {
        if *s {
            remap[i] = next;
            next += 1;
        }
    }
    let old = std::mem::take(&mut f.blocks);
    for (i, mut b) in old.into_iter().enumerate() {
        if !seen[i] {
            continue;
        }
        let fix = |id: &mut BlockId| id.0 = remap[id.0 as usize];
        match &mut b.term {
            Terminator::Jump(t) => fix(t),
            Terminator::Branch { then, els, .. } => {
                fix(then);
                fix(els);
            }
            _ => {}
        }
        f.blocks.push(b);
    }
}

/// Makes every temporary block-local, as the IR requires.
///
/// An operand evaluated before a later operand that branches (an `if`
/// expression, `&&`, `||`, a block with a loop) is defined in one block and
/// used in the block where the branches join. Each such temporary is
/// stored in a new local at the end of its defining block and loaded again
/// at the start of each block that uses it. Evaluation order makes the
/// definition run before every such use, so the local always holds the
/// value.
pub fn localize_temps(f: &mut Function) {
    let mut def_block = vec![usize::MAX; f.temps.len()];
    for (bi, b) in f.blocks.iter().enumerate() {
        for i in &b.insts {
            if let Some(d) = i.def() {
                def_block[d.0 as usize] = bi;
            }
        }
    }
    let mut foreign: Vec<Vec<Temp>> = vec![Vec::new(); f.blocks.len()];
    for (bi, b) in f.blocks.iter().enumerate() {
        let uses = b.insts.iter().flat_map(Inst::uses).chain(b.term.used());
        for t in uses {
            if def_block[t.0 as usize] != bi && !foreign[bi].contains(&t) {
                foreign[bi].push(t);
            }
        }
    }
    let mut spilled: Vec<Temp> = foreign.iter().flatten().copied().collect();
    spilled.sort();
    spilled.dedup();
    let mut slot = std::collections::HashMap::new();
    for t in spilled {
        let ty = f.temp_type(t);
        f.locals.push(LocalType::Scalar(ty));
        let l = Local(f.locals.len() as u32 - 1);
        f.blocks[def_block[t.0 as usize]]
            .insts
            .push(Inst::Store { local: l, value: t });
        slot.insert(t, l);
    }
    for (bi, temps) in foreign.into_iter().enumerate() {
        if temps.is_empty() {
            continue;
        }
        let mut rename = std::collections::HashMap::new();
        let mut loads = Vec::new();
        for t in temps {
            f.temps.push(f.temp_type(t));
            let t2 = Temp(f.temps.len() as u32 - 1);
            loads.push(Inst::Load {
                dst: t2,
                local: slot[&t],
            });
            rename.insert(t, t2);
        }
        let r = |t: Temp| *rename.get(&t).unwrap_or(&t);
        let b = &mut f.blocks[bi];
        for i in &mut b.insts {
            i.rename(&r, &|l| l);
        }
        b.term.rename(&r, &|b| b);
        loads.append(&mut b.insts);
        b.insts = loads;
    }
}
