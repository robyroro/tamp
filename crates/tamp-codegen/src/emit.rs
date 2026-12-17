//! Translation of IR functions to Cranelift IR.

use crate::runtime::{Runtime, unreachable_code};
use crate::{CodegenError, backend};
use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{
    AbiParam, Block, Function, InstBuilder, MemFlagsData, StackSlot, StackSlotData, StackSlotKind,
    UserFuncName, Value, types,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{FuncId, Linkage, Module as _, ModuleError};
use cranelift_object::ObjectModule;
use std::collections::HashMap;
use tamp_ir::ir::{self as air, Arg, BinOp, CmpOp, Const, Inst, LocalType, Terminator, TrapKind, Type, UnOp};

pub(crate) fn describe_module_error(e: &ModuleError) -> CodegenError {
    match e {
        ModuleError::Compilation(inner) => CodegenError::Backend(format!("{inner:?}")),
        other => CodegenError::Backend(other.to_string()),
    }
}

pub(crate) fn clif(t: Type) -> types::Type {
    match t {
        Type::I8 | Type::U8 | Type::Bool => types::I8,
        Type::I16 | Type::U16 => types::I16,
        Type::I32 | Type::U32 => types::I32,
        Type::I64 | Type::U64 => types::I64,
        Type::F32 => types::F32,
        Type::F64 => types::F64,
    }
}

/// Converts an `i64` offset to the pointer type.
pub(crate) fn to_ptr(b: &mut FunctionBuilder, ptr_ty: types::Type, v: Value) -> Value {
    if ptr_ty == types::I64 {
        v
    } else {
        b.ins().ireduce(ptr_ty, v)
    }
}

/// Upper estimate of the stack a call to `f` needs, used by the stack check
/// in the caller: array locals, 16 bytes per scalar local and temporary
/// (registers and spill slots), and a fixed allowance for the frame
/// header and saved registers. Spill space not covered here is absorbed by
/// the headroom between the stack budget and the real stack size.
pub(crate) fn frame_estimate(f: &air::Function) -> u64 {
    let mut bytes = 4096 + 16 * f.temps.len() as u64;
    for (i, l) in f.locals.iter().enumerate() {
        bytes += match l {
            LocalType::Array(t, n) if i >= f.param_count as usize => u64::from(t.bytes() * n),
            _ => 16,
        };
    }
    bytes
}

/// Emits `sp < limit + needed`: true when a call needing `needed` bytes of
/// stack would go below the budget recorded by the entry point.
pub(crate) fn stack_exhausted(
    b: &mut FunctionBuilder,
    obj: &mut ObjectModule,
    rt: &Runtime,
    needed: u64,
) -> Value {
    let ptr_ty = obj.target_config().pointer_type();
    let g = obj.declare_data_in_func(rt.stack_limit, b.func);
    let addr = b.ins().symbol_value(ptr_ty, g);
    let limit = b.ins().load(ptr_ty, MemFlagsData::trusted(), addr, 0);
    let floor = b.ins().iadd_imm_s(limit, needed as i64);
    let sp = b.ins().get_stack_pointer(ptr_ty);
    b.ins().icmp(IntCC::UnsignedLessThan, sp, floor)
}

fn symbol(name: &str) -> String {
    format!("__tamp_fn_{name}")
}

pub(crate) fn declare_functions(
    obj: &mut ObjectModule,
    m: &air::Module,
) -> Result<Vec<FuncId>, CodegenError> {
    let ptr = obj.target_config().pointer_type();
    let mut ids = Vec::new();
    for f in &m.funcs {
        let mut sig = obj.make_signature();
        for l in &f.locals[..f.param_count as usize] {
            sig.params.push(AbiParam::new(match l {
                LocalType::Scalar(t) => clif(*t),
                LocalType::Array(..) => ptr,
            }));
        }
        if let Some(r) = f.ret {
            sig.returns.push(AbiParam::new(clif(r)));
        }
        ids.push(
            obj.declare_function(&symbol(&f.name), Linkage::Local, &sig)
                .map_err(backend)?,
        );
    }
    Ok(ids)
}

#[derive(Clone, Copy)]
enum Storage {
    Var(Variable),
    /// Array in this function's stack frame.
    Slot(StackSlot),
    /// Array parameter: pointer to the caller's (read-only) storage.
    Ptr(Value),
}

struct Cx<'a, 'b> {
    obj: &'a mut ObjectModule,
    f: &'a air::Function,
    funcs: &'a [FuncId],
    frames: &'a [u64],
    rt: &'a Runtime,
    b: FunctionBuilder<'b>,
    ptr: types::Type,
    storage: Vec<Storage>,
    temps: Vec<Option<Value>>,
    trap_blocks: HashMap<TrapKind, Block>,
    /// Stack the calls of the current block need, until the first of them
    /// has checked it. The stack pointer does not move within a function
    /// body, so one check for the largest callee frame covers them all.
    stack_check_due: Option<u64>,
}

pub(crate) fn define_function(
    obj: &mut ObjectModule,
    f: &air::Function,
    funcs: &[FuncId],
    frames: &[u64],
    id: FuncId,
    rt: &Runtime,
) -> Result<(), CodegenError> {
    let decl = obj.declarations().get_function_decl(id);
    let mut ctx = Context::for_function(Function::with_name_signature(
        UserFuncName::user(0, id.as_u32()),
        decl.signature.clone(),
    ));
    let mut fbc = FunctionBuilderContext::new();
    let ptr = obj.target_config().pointer_type();
    {
        let b = FunctionBuilder::new(&mut ctx.func, &mut fbc);
        let mut cx = Cx {
            obj,
            f,
            funcs,
            frames,
            rt,
            b,
            ptr,
            storage: Vec::new(),
            temps: vec![None; f.temps.len()],
            trap_blocks: HashMap::new(),
            stack_check_due: None,
        };
        cx.translate();
        cx.b.seal_all_blocks();
        let cfg = cx.obj.target_config();
        cx.b.finalize(cfg);
    }
    obj.define_function(id, &mut ctx)
        .map_err(|e| describe_module_error(&e))
}

/// Successor blocks of a terminator, one entry per edge.
fn successors(t: &Terminator) -> Vec<air::BlockId> {
    match *t {
        Terminator::Jump(to) => vec![to],
        Terminator::Branch { then, els, .. } => vec![then, els],
        Terminator::Return(_) | Terminator::Unreachable => vec![],
    }
}

impl Cx<'_, '_> {
    fn translate(&mut self) {
        let blocks: Vec<Block> = self.f.blocks.iter().map(|_| self.b.create_block()).collect();
        let entry = blocks[0];
        // A separate entry block holds parameter and local setup, so IR block
        // 0 may be a loop header.
        let setup = self.b.create_block();
        self.b.append_block_params_for_function_params(setup);
        self.b.switch_to_block(setup);
        let params = self.b.block_params(setup).to_vec();
        for (i, l) in self.f.locals.iter().enumerate() {
            let s = match *l {
                LocalType::Scalar(t) => {
                    let v = self.b.declare_var(clif(t));
                    let init = if i < self.f.param_count as usize {
                        params[i]
                    } else {
                        // Lowering stores before every load; the zero only
                        // makes the frame contents deterministic.
                        self.zero(t)
                    };
                    self.b.def_var(v, init);
                    Storage::Var(v)
                }
                LocalType::Array(..) if i < self.f.param_count as usize => Storage::Ptr(params[i]),
                LocalType::Array(t, n) => {
                    let size = t.bytes() * n;
                    let align = t.bytes().trailing_zeros() as u8;
                    let slot = self.b.create_sized_stack_slot(StackSlotData::new(
                        StackSlotKind::ExplicitSlot,
                        size,
                        align,
                    ));
                    // IR locals start zeroed (as in the interpreter). Lowering
                    // writes arrays before reading them, but the verifier does
                    // not prove that, so stack memory is never left
                    // uninitialized.
                    let addr = self.b.ins().stack_addr(self.ptr, slot, 0);
                    let cfg = self.obj.target_config();
                    self.b.emit_small_memset(
                        cfg,
                        addr,
                        0,
                        u64::from(size),
                        t.bytes() as u8,
                        MemFlagsData::trusted(),
                    );
                    Storage::Slot(slot)
                }
            };
            self.storage.push(s);
        }
        self.b.ins().jump(entry, &[]);

        // Seal each block as soon as its last incoming edge has been
        // emitted. Sealing early lets cranelift-frontend remove block
        // parameters that only pass a value through a loop unchanged;
        // sealing everything at the end leaves some of them, which hides
        // loop-invariant values from Cranelift's loop-invariant code
        // motion. Blocks created during translation (checks, fills) are
        // sealed at the end.
        let mut incoming = vec![0u32; blocks.len()];
        incoming[0] = 1;
        for block in &self.f.blocks {
            for s in successors(&block.term) {
                incoming[s.0 as usize] += 1;
            }
        }
        let mut arrive = |b: &mut FunctionBuilder, to: usize| {
            incoming[to] -= 1;
            if incoming[to] == 0 {
                b.seal_block(blocks[to]);
            }
        };
        arrive(&mut self.b, 0);

        for (bi, block) in self.f.blocks.iter().enumerate() {
            self.b.switch_to_block(blocks[bi]);
            self.stack_check_due = block
                .insts
                .iter()
                .filter_map(|i| match i {
                    Inst::Call { func, .. } => Some(self.frames[func.0 as usize]),
                    _ => None,
                })
                .max();
            for inst in &block.insts {
                self.inst(inst);
            }
            match &block.term {
                Terminator::Jump(t) => {
                    self.b.ins().jump(blocks[t.0 as usize], &[]);
                }
                Terminator::Branch { cond, then, els } => {
                    let c = self.val(*cond);
                    self.b
                        .ins()
                        .brif(c, blocks[then.0 as usize], &[], blocks[els.0 as usize], &[]);
                }
                Terminator::Return(v) => {
                    let vals: Vec<Value> = v.iter().map(|t| self.val(*t)).collect();
                    self.b.ins().return_(&vals);
                }
                Terminator::Unreachable => {
                    self.b.ins().trap(unreachable_code());
                }
            }
            for s in successors(&block.term) {
                arrive(&mut self.b, s.0 as usize);
            }
        }

        let mut traps: Vec<(TrapKind, Block)> = self.trap_blocks.iter().map(|(k, b)| (*k, *b)).collect();
        traps.sort_by_key(|(k, _)| *k as u8);
        for (k, tb) in traps {
            self.b.switch_to_block(tb);
            self.b.set_cold_block(tb);
            let fid = self.rt.trap_fn(k);
            let fref = self.obj.declare_func_in_func(fid, self.b.func);
            self.b.ins().call(fref, &[]);
            self.b.ins().trap(unreachable_code());
        }
    }

    /// Integer constant of IR type `t`. Cranelift expects immediates of
    /// narrow types zero-extended from the type's width.
    fn int_const(&mut self, t: Type, v: i128) -> Value {
        let bits = t.bits();
        let imm = if bits == 64 {
            v as i64
        } else {
            (v & ((1i128 << bits) - 1)) as i64
        };
        self.b.ins().iconst(clif(t), imm)
    }

    /// `x <cc> v` where `x` has IR type `t`.
    fn cmp_const(&mut self, cc: IntCC, t: Type, x: Value, v: i128) -> Value {
        let c = self.int_const(t, v);
        self.b.ins().icmp(cc, x, c)
    }

    fn zero(&mut self, t: Type) -> Value {
        match t {
            Type::F32 => self.b.ins().f32const(0.0),
            Type::F64 => self.b.ins().f64const(0.0),
            _ => self.b.ins().iconst(clif(t), 0),
        }
    }

    fn val(&self, t: air::Temp) -> Value {
        self.temps[t.0 as usize].expect("verified: temp defined before use")
    }

    fn set(&mut self, t: air::Temp, v: Value) {
        self.temps[t.0 as usize] = Some(v);
    }

    fn trap_block(&mut self, k: TrapKind) -> Block {
        if let Some(b) = self.trap_blocks.get(&k) {
            return *b;
        }
        let b = self.b.create_block();
        self.trap_blocks.insert(k, b);
        b
    }

    /// Continues in a new block if `cond` is zero; traps with `k` otherwise.
    fn trap_if(&mut self, cond: Value, k: TrapKind) {
        let tb = self.trap_block(k);
        let cont = self.b.create_block();
        self.b.ins().brif(cond, tb, &[], cont, &[]);
        self.b.switch_to_block(cont);
    }

    fn array_base(&mut self, l: air::Local) -> Value {
        match self.storage[l.0 as usize] {
            Storage::Slot(s) => self.b.ins().stack_addr(self.ptr, s, 0),
            Storage::Ptr(p) => p,
            Storage::Var(_) => unreachable!("verified: array local"),
        }
    }

    fn var(&self, l: air::Local) -> Variable {
        match self.storage[l.0 as usize] {
            Storage::Var(v) => v,
            _ => unreachable!("verified: scalar local"),
        }
    }

    /// Bounds-checked address of element `index` of array local `l`.
    fn elem_addr(&mut self, l: air::Local, index: air::Temp, proven: bool) -> Value {
        let (elem, len) = match self.f.local_type(l) {
            LocalType::Array(e, n) => (e, n),
            LocalType::Scalar(_) => unreachable!("verified: array local"),
        };
        let it = self.f.temp_type(index);
        let iv = self.val(index);
        let i64v = self.extend_to_i64(iv, it);
        if !proven {
            // Unsigned comparison also rejects negative signed indices.
            let oob = self
                .b
                .ins()
                .icmp_imm_s(IntCC::UnsignedGreaterThanOrEqual, i64v, i64::from(len));
            self.trap_if(oob, TrapKind::IndexOutOfBounds);
        }
        let scaled = self.b.ins().imul_imm_s(i64v, i64::from(elem.bytes()));
        let off = to_ptr(&mut self.b, self.ptr, scaled);
        let base = self.array_base(l);
        self.b.ins().iadd(base, off)
    }

    fn extend_to_i64(&mut self, v: Value, t: Type) -> Value {
        if t.bits() == 64 {
            v
        } else if t.is_signed() {
            self.b.ins().sextend(types::I64, v)
        } else {
            self.b.ins().uextend(types::I64, v)
        }
    }

    fn inst(&mut self, inst: &Inst) {
        match inst {
            Inst::Const { dst, value } => {
                let v = match *value {
                    Const::Int(t, x) => self.int_const(t, x),
                    Const::F32(x) => self.b.ins().f32const(x),
                    Const::F64(x) => self.b.ins().f64const(x),
                    Const::Bool(x) => self.b.ins().iconst(types::I8, i64::from(x)),
                };
                self.set(*dst, v);
            }
            Inst::Unary { dst, op, a } => {
                let t = self.f.temp_type(*a);
                let x = self.val(*a);
                let v = match (op, t) {
                    (UnOp::Neg, t) if t.is_float() => self.b.ins().fneg(x),
                    (UnOp::Neg, t) => {
                        let (min, _) = t.int_range();
                        let is_min = self.cmp_const(IntCC::Equal, t, x, min);
                        self.trap_if(is_min, TrapKind::IntegerOverflow);
                        self.b.ins().ineg(x)
                    }
                    (UnOp::Not, Type::Bool) => self.b.ins().bxor_imm_u(x, 1),
                    (UnOp::Not, _) => self.b.ins().bnot(x),
                };
                self.set(*dst, v);
            }
            Inst::Binary { dst, op, a, b } => {
                let t = self.f.temp_type(*dst);
                let (x, y) = (self.val(*a), self.val(*b));
                let v = self.binary(*op, t, x, y);
                self.set(*dst, v);
            }
            Inst::Cmp { dst, op, a, b } => {
                let t = self.f.temp_type(*a);
                let (x, y) = (self.val(*a), self.val(*b));
                let v = if t.is_float() {
                    let cc = match op {
                        CmpOp::Eq => FloatCC::Equal,
                        CmpOp::Ne => FloatCC::NotEqual,
                        CmpOp::Lt => FloatCC::LessThan,
                        CmpOp::Le => FloatCC::LessThanOrEqual,
                        CmpOp::Gt => FloatCC::GreaterThan,
                        CmpOp::Ge => FloatCC::GreaterThanOrEqual,
                    };
                    self.b.ins().fcmp(cc, x, y)
                } else {
                    let signed = t.is_signed();
                    let cc = match (op, signed) {
                        (CmpOp::Eq, _) => IntCC::Equal,
                        (CmpOp::Ne, _) => IntCC::NotEqual,
                        (CmpOp::Lt, true) => IntCC::SignedLessThan,
                        (CmpOp::Le, true) => IntCC::SignedLessThanOrEqual,
                        (CmpOp::Gt, true) => IntCC::SignedGreaterThan,
                        (CmpOp::Ge, true) => IntCC::SignedGreaterThanOrEqual,
                        (CmpOp::Lt, false) => IntCC::UnsignedLessThan,
                        (CmpOp::Le, false) => IntCC::UnsignedLessThanOrEqual,
                        (CmpOp::Gt, false) => IntCC::UnsignedGreaterThan,
                        (CmpOp::Ge, false) => IntCC::UnsignedGreaterThanOrEqual,
                    };
                    self.b.ins().icmp(cc, x, y)
                };
                self.set(*dst, v);
            }
            Inst::Convert { dst, a, proven } => {
                let (from, to) = (self.f.temp_type(*a), self.f.temp_type(*dst));
                let x = self.val(*a);
                let v = self.convert(x, from, to, *proven);
                self.set(*dst, v);
            }
            Inst::Load { dst, local } => {
                let v = self.b.use_var(self.var(*local));
                self.set(*dst, v);
            }
            Inst::Store { local, value } => {
                let v = self.val(*value);
                let var = self.var(*local);
                self.b.def_var(var, v);
            }
            Inst::LoadElem {
                dst,
                array,
                index,
                proven,
            } => {
                let addr = self.elem_addr(*array, *index, *proven);
                let t = clif(self.f.temp_type(*dst));
                let v = self.b.ins().load(t, MemFlagsData::trusted(), addr, 0);
                self.set(*dst, v);
            }
            Inst::StoreElem {
                array,
                index,
                value,
                proven,
            } => {
                let addr = self.elem_addr(*array, *index, *proven);
                let v = self.val(*value);
                self.b.ins().store(MemFlagsData::trusted(), v, addr, 0);
            }
            Inst::CopyArray { dst, src } => {
                let LocalType::Array(t, n) = self.f.local_type(*dst) else {
                    unreachable!("verified: array copy")
                };
                let d = self.array_base(*dst);
                let s = self.array_base(*src);
                let align = t.bytes() as u8;
                let cfg = self.obj.target_config();
                self.b.emit_small_memory_copy(
                    cfg,
                    d,
                    s,
                    u64::from(t.bytes() * n),
                    align,
                    align,
                    true,
                    MemFlagsData::trusted(),
                );
            }
            Inst::FillArray { array, value } => self.fill(*array, *value),
            Inst::Call { dst, func, args } => {
                if let Some(needed) = self.stack_check_due.take() {
                    let over = stack_exhausted(&mut self.b, self.obj, self.rt, needed);
                    self.trap_if(over, TrapKind::StackOverflow);
                }
                let mut vals = Vec::new();
                for a in args {
                    vals.push(match a {
                        Arg::Temp(t) => self.val(*t),
                        Arg::Array(l) => self.array_base(*l),
                    });
                }
                let fref = self
                    .obj
                    .declare_func_in_func(self.funcs[func.0 as usize], self.b.func);
                let call = self.b.ins().call(fref, &vals);
                if let Some(d) = dst {
                    let r = self.b.inst_results(call)[0];
                    self.set(*d, r);
                }
            }
            Inst::Print { value } => {
                let t = self.f.temp_type(*value);
                let x = self.val(*value);
                if t == Type::Bool {
                    let fref = self.obj.declare_func_in_func(self.rt.print_bool, self.b.func);
                    self.b.ins().call(fref, &[x]);
                } else if t.is_float() {
                    let bits = if t == Type::F64 {
                        self.b.ins().bitcast(types::I64, MemFlagsData::new(), x)
                    } else {
                        let b32 = self.b.ins().bitcast(types::I32, MemFlagsData::new(), x);
                        self.b.ins().uextend(types::I64, b32)
                    };
                    let is_f64 = self.b.ins().iconst(types::I8, i64::from(t == Type::F64));
                    let print_float = self
                        .rt
                        .float
                        .as_ref()
                        .expect("declared for modules that print floats")
                        .print_float;
                    let fref = self.obj.declare_func_in_func(print_float, self.b.func);
                    self.b.ins().call(fref, &[bits, is_f64]);
                } else {
                    let wide = self.extend_to_i64(x, t);
                    let signed = self.b.ins().iconst(types::I8, i64::from(t.is_signed()));
                    let fref = self.obj.declare_func_in_func(self.rt.print_int, self.b.func);
                    self.b.ins().call(fref, &[wide, signed]);
                }
            }
        }
    }

    fn fill(&mut self, array: air::Local, value: air::Temp) {
        let LocalType::Array(t, n) = self.f.local_type(array) else {
            unreachable!("verified: array fill")
        };
        let v = self.val(value);
        let base = self.array_base(array);
        let i = self.b.declare_var(types::I64);
        let zero = self.b.ins().iconst(types::I64, 0);
        self.b.def_var(i, zero);
        let (head, body, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        self.b.ins().jump(head, &[]);
        self.b.switch_to_block(head);
        let iv = self.b.use_var(i);
        let more = self.b.ins().icmp_imm_s(IntCC::UnsignedLessThan, iv, i64::from(n));
        self.b.ins().brif(more, body, &[], done, &[]);
        self.b.switch_to_block(body);
        let iv = self.b.use_var(i);
        let scaled = self.b.ins().imul_imm_s(iv, i64::from(t.bytes()));
        let off = to_ptr(&mut self.b, self.ptr, scaled);
        let addr = self.b.ins().iadd(base, off);
        self.b.ins().store(MemFlagsData::trusted(), v, addr, 0);
        let next = self.b.ins().iadd_imm_s(iv, 1);
        self.b.def_var(i, next);
        self.b.ins().jump(head, &[]);
        self.b.switch_to_block(done);
    }

    fn binary(&mut self, op: BinOp, t: Type, x: Value, y: Value) -> Value {
        if t.is_float() {
            return match op {
                BinOp::Add => self.b.ins().fadd(x, y),
                BinOp::Sub => self.b.ins().fsub(x, y),
                BinOp::Mul => self.b.ins().fmul(x, y),
                BinOp::Div => self.b.ins().fdiv(x, y),
                _ => unreachable!("verified: float {op:?}"),
            };
        }
        let signed = t.is_signed();
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => self.checked_arith(op, t, x, y),
            BinOp::Div | BinOp::Rem => {
                let zero = self.cmp_const(IntCC::Equal, t, y, 0);
                self.trap_if(zero, TrapKind::DivisionByZero);
                if signed {
                    let (min, _) = t.int_range();
                    let is_min = self.cmp_const(IntCC::Equal, t, x, min);
                    let is_neg1 = self.cmp_const(IntCC::Equal, t, y, -1);
                    let both = self.b.ins().band(is_min, is_neg1);
                    self.trap_if(both, TrapKind::IntegerOverflow);
                }
                match (op, signed) {
                    (BinOp::Div, true) => self.b.ins().sdiv(x, y),
                    (BinOp::Div, false) => self.b.ins().udiv(x, y),
                    (_, true) => self.b.ins().srem(x, y),
                    (_, false) => self.b.ins().urem(x, y),
                }
            }
            // Proven operations cannot overflow: no check.
            BinOp::AddWrap | BinOp::AddProven => self.b.ins().iadd(x, y),
            BinOp::SubWrap | BinOp::SubProven => self.b.ins().isub(x, y),
            BinOp::MulWrap | BinOp::MulProven => self.b.ins().imul(x, y),
            BinOp::And => self.b.ins().band(x, y),
            BinOp::Or => self.b.ins().bor(x, y),
            BinOp::Xor => self.b.ins().bxor(x, y),
            BinOp::Shl | BinOp::Shr => {
                // Unsigned comparison also rejects negative signed amounts.
                let bad = self.cmp_const(IntCC::UnsignedGreaterThanOrEqual, t, y, i128::from(t.bits()));
                self.trap_if(bad, TrapKind::ShiftOutOfRange);
                match (op, signed) {
                    (BinOp::Shl, _) => self.b.ins().ishl(x, y),
                    (_, true) => self.b.ins().sshr(x, y),
                    (_, false) => self.b.ins().ushr(x, y),
                }
            }
        }
    }

    /// Checked `+`, `-`, `*`, using Cranelift's overflow instructions at the
    /// operand's own width.
    fn checked_arith(&mut self, op: BinOp, t: Type, x: Value, y: Value) -> Value {
        let (r, of) = match (op, t.is_signed()) {
            (BinOp::Add, true) => self.b.ins().sadd_overflow(x, y),
            (BinOp::Add, false) => self.b.ins().uadd_overflow(x, y),
            (BinOp::Sub, true) => self.b.ins().ssub_overflow(x, y),
            (BinOp::Sub, false) => self.b.ins().usub_overflow(x, y),
            (BinOp::Mul, true) => self.b.ins().smul_overflow(x, y),
            (BinOp::Mul, false) => self.b.ins().umul_overflow(x, y),
            _ => unreachable!("checked_arith: not + - *"),
        };
        self.trap_if(of, TrapKind::IntegerOverflow);
        r
    }

    /// `proven`: an integer source is known to fit the target.
    fn convert(&mut self, x: Value, from: Type, to: Type, proven: bool) -> Value {
        if from == to {
            return x;
        }
        match (from.is_float(), to.is_float()) {
            (false, false) => self.int_to_int(x, from, to, proven),
            (false, true) => {
                let wide = self.extend_to_i64(x, from);
                if from.is_signed() {
                    self.b.ins().fcvt_from_sint(clif(to), wide)
                } else {
                    self.b.ins().fcvt_from_uint(clif(to), wide)
                }
            }
            (true, true) => {
                if to == Type::F64 {
                    self.b.ins().fpromote(types::F64, x)
                } else {
                    self.b.ins().fdemote(types::F32, x)
                }
            }
            (true, false) => {
                let t = self.b.ins().trunc(x);
                let (lo, hi) = to.int_range();
                // Both bounds are powers of two (or zero) and exact in f32/f64.
                let (lo_c, hi_c) = if from == Type::F32 {
                    (
                        self.b.ins().f32const(lo as f32),
                        self.b.ins().f32const((hi + 1) as f32),
                    )
                } else {
                    (
                        self.b.ins().f64const(lo as f64),
                        self.b.ins().f64const((hi + 1) as f64),
                    )
                };
                let ge = self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, t, lo_c);
                let lt = self.b.ins().fcmp(FloatCC::LessThan, t, hi_c);
                let ok = self.b.ins().band(ge, lt);
                let bad = self.b.ins().bxor_imm_u(ok, 1);
                self.trap_if(bad, TrapKind::ConversionOutOfRange);
                let wide = if to == Type::U64 {
                    self.b.ins().fcvt_to_uint_sat(types::I64, t)
                } else {
                    self.b.ins().fcvt_to_sint_sat(types::I64, t)
                };
                if to.bits() == 64 {
                    wide
                } else {
                    self.b.ins().ireduce(clif(to), wide)
                }
            }
        }
    }

    fn int_to_int(&mut self, x: Value, from: Type, to: Type, proven: bool) -> Value {
        let (sb, tb) = (from.bits(), to.bits());
        let (ss, ts) = (from.is_signed(), to.is_signed());
        let (tmin, tmax) = to.int_range();
        let (_, smax) = from.int_range();
        // Lower bound can be violated only by a signed source going to an
        // unsigned or narrower type.
        if !proven && ss && (!ts || tb < sb) {
            let bound = if ts { tmin } else { 0 };
            let bad = self.cmp_const(IntCC::SignedLessThan, from, x, bound);
            self.trap_if(bad, TrapKind::ConversionOutOfRange);
        }
        if !proven && tmax < smax {
            let cc = if ss {
                IntCC::SignedGreaterThan
            } else {
                IntCC::UnsignedGreaterThan
            };
            let bad = self.cmp_const(cc, from, x, tmax);
            self.trap_if(bad, TrapKind::ConversionOutOfRange);
        }
        match tb.cmp(&sb) {
            std::cmp::Ordering::Less => self.b.ins().ireduce(clif(to), x),
            std::cmp::Ordering::Greater if ss => self.b.ins().sextend(clif(to), x),
            std::cmp::Ordering::Greater => self.b.ins().uextend(clif(to), x),
            std::cmp::Ordering::Equal => x,
        }
    }
}
