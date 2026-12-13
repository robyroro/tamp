//! Runtime support generated as Cranelift IR: output, traps and the process
//! entry point. Keeping the runtime in generated code avoids shipping a
//! separate runtime library and a C compiler dependency.

use crate::{CodegenError, backend, emit, float};
use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{
    AbiParam, Function, InstBuilder, MemFlagsData, Signature, StackSlotData, StackSlotKind, TrapCode,
    UserFuncName, types,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module as _};
use cranelift_object::ObjectModule;
use tamp_ir::ir::{TRAP_EXIT_STATUS, TrapKind};

/// Stack available to Tamp code, measured down from the stack pointer at
/// entry to C `main`. The real stack must be larger by a safety margin
/// (spill slots the frame estimate does not see, runtime and C library
/// frames): Windows executables are linked with an 8 MiB stack, and Linux
/// and macOS main threads have 8 MiB by default.
pub(crate) const STACK_BUDGET: i64 = 4 * 1024 * 1024;

pub(crate) fn is_windows() -> bool {
    cfg!(windows)
}

/// Trap code used for `unreachable` and after calls that do not return.
pub(crate) fn unreachable_code() -> TrapCode {
    TrapCode::unwrap_user(1)
}

pub(crate) struct Runtime {
    write: FuncId,
    exit: FuncId,
    setmode: Option<FuncId>,
    pub write_all: FuncId,
    pub print_int: FuncId,
    pub print_bool: FuncId,
    /// Float printer and its tables; only in programs that print floats.
    pub float: Option<float::FloatRuntime>,
    pub traps: Vec<(TrapKind, FuncId)>,
    entry: FuncId,
    /// Lowest stack address Tamp frames may use; written once by `main`.
    pub stack_limit: DataId,
    trap_messages: Vec<DataId>,
    true_text: DataId,
    false_text: DataId,
}

fn sig(obj: &ObjectModule, params: &[types::Type], ret: Option<types::Type>) -> Signature {
    let mut s = obj.make_signature();
    s.params.extend(params.iter().map(|&t| AbiParam::new(t)));
    s.returns.extend(ret.map(AbiParam::new));
    s
}

fn data(obj: &mut ObjectModule, name: &str, bytes: &[u8]) -> Result<DataId, CodegenError> {
    let id = obj
        .declare_data(name, Linkage::Local, false, false)
        .map_err(backend)?;
    let mut d = DataDescription::new();
    d.define(bytes.to_vec().into_boxed_slice());
    obj.define_data(id, &d).map_err(backend)?;
    Ok(id)
}

impl Runtime {
    pub fn declare(obj: &mut ObjectModule, prints_floats: bool) -> Result<Runtime, CodegenError> {
        let ptr = obj.target_config().pointer_type();
        let (i8, i32, i64) = (types::I8, types::I32, types::I64);

        // `_write(int, const void*, unsigned)` on Windows (UCRT);
        // `write(int, const void*, size_t) -> ssize_t` elsewhere.
        let (write_name, write_sig) = if is_windows() {
            ("_write", sig(obj, &[i32, ptr, i32], Some(i32)))
        } else {
            ("write", sig(obj, &[i32, ptr, ptr], Some(ptr)))
        };
        let write = obj
            .declare_function(write_name, Linkage::Import, &write_sig)
            .map_err(backend)?;
        let exit = obj
            .declare_function("exit", Linkage::Import, &sig(obj, &[i32], None))
            .map_err(backend)?;
        let setmode = if is_windows() {
            Some(
                obj.declare_function("_setmode", Linkage::Import, &sig(obj, &[i32, i32], Some(i32)))
                    .map_err(backend)?,
            )
        } else {
            None
        };

        let local = |obj: &mut ObjectModule, name: &str, s: &Signature| {
            obj.declare_function(name, Linkage::Local, s).map_err(backend)
        };
        let write_all = local(obj, "__tamp_rt_write_all", &sig(obj, &[i32, ptr, i64], None))?;
        let print_int = local(obj, "__tamp_rt_print_int", &sig(obj, &[i64, i8], None))?;
        let print_bool = local(obj, "__tamp_rt_print_bool", &sig(obj, &[i8], None))?;
        let table = |obj: &mut ObjectModule, name: &str, entries: &[u128]| {
            let id = obj
                .declare_data(name, Linkage::Local, false, false)
                .map_err(backend)?;
            let mut d = DataDescription::new();
            d.define(float::table_bytes(entries).into_boxed_slice());
            d.set_align(16);
            obj.define_data(id, &d).map_err(backend)?;
            Ok::<_, CodegenError>(id)
        };
        let float = if prints_floats {
            let tables = float::tables();
            Some(float::FloatRuntime {
                print_float: local(obj, "__tamp_rt_print_float", &sig(obj, &[i64, i8], None))?,
                pow5_factor: local(obj, "__tamp_rt_pow5_factor", &sig(obj, &[i64], Some(i64)))?,
                write_all,
                pow5: table(obj, "__tamp_rt_pow5", &tables.pow5)?,
                pow5_inv: table(obj, "__tamp_rt_pow5_inv", &tables.pow5_inv)?,
            })
        } else {
            None
        };
        let mut traps = Vec::new();
        let mut trap_messages = Vec::new();
        for k in TrapKind::ALL {
            traps.push((
                k,
                local(obj, &format!("__tamp_rt_trap_{}", k.name()), &sig(obj, &[], None))?,
            ));
            trap_messages.push(data(
                obj,
                &format!("__tamp_rt_msg_{}", k.name()),
                k.message().as_bytes(),
            )?);
        }
        let entry = obj
            .declare_function("main", Linkage::Export, &sig(obj, &[i32, ptr], Some(i32)))
            .map_err(backend)?;
        let stack_limit = obj
            .declare_data("__tamp_rt_stack_limit", Linkage::Local, true, false)
            .map_err(backend)?;
        let mut d = DataDescription::new();
        d.define_zeroinit(ptr.bytes() as usize);
        obj.define_data(stack_limit, &d).map_err(backend)?;
        let true_text = data(obj, "__tamp_rt_true", b"true\n")?;
        let false_text = data(obj, "__tamp_rt_false", b"false\n")?;
        Ok(Runtime {
            write,
            exit,
            setmode,
            write_all,
            print_int,
            print_bool,
            float,
            traps,
            entry,
            stack_limit,
            trap_messages,
            true_text,
            false_text,
        })
    }

    pub fn trap_fn(&self, k: TrapKind) -> FuncId {
        self.traps
            .iter()
            .find(|(t, _)| *t == k)
            .map(|(_, f)| *f)
            .expect("every trap kind has a handler")
    }

    pub fn define(
        &self,
        obj: &mut ObjectModule,
        m: &tamp_ir::Module,
        funcs: &[FuncId],
        frames: &[u64],
    ) -> Result<(), CodegenError> {
        self.define_write_all(obj)?;
        self.define_print_int(obj)?;
        self.define_print_bool(obj)?;
        if let Some(fr) = &self.float {
            Self::build(obj, fr.pow5_factor, |_, b| {
                float::define_pow5_factor(b);
                Ok(())
            })?;
            Self::build(obj, fr.print_float, |obj, b| {
                float::define_print_float(obj, b, fr);
                Ok(())
            })?;
        }
        for (i, (_, f)) in self.traps.iter().enumerate() {
            self.define_trap(obj, *f, self.trap_messages[i])?;
        }
        self.define_entry(obj, m, funcs, frames)
    }

    fn build(
        obj: &mut ObjectModule,
        id: FuncId,
        body: impl FnOnce(&mut ObjectModule, &mut FunctionBuilder) -> Result<(), CodegenError>,
    ) -> Result<(), CodegenError> {
        let decl = obj.declarations().get_function_decl(id);
        let mut ctx = Context::for_function(Function::with_name_signature(
            UserFuncName::user(0, id.as_u32()),
            decl.signature.clone(),
        ));
        let mut fbc = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbc);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            body(obj, &mut b)?;
            b.seal_all_blocks();
            b.finalize(obj.target_config());
        }
        obj.define_function(id, &mut ctx)
            .map_err(|e| emit::describe_module_error(&e))
    }

    /// `write_all(fd, ptr, len)`: writes all bytes, retrying partial writes;
    /// stops silently if the descriptor reports an error.
    fn define_write_all(&self, obj: &mut ObjectModule) -> Result<(), CodegenError> {
        let write = self.write;
        Self::build(obj, self.write_all, |obj, b| {
            let ptr_ty = obj.target_config().pointer_type();
            let entry = b.current_block().expect("in entry");
            let params = b.block_params(entry).to_vec();
            let (fd, p0, n0) = (params[0], params[1], params[2]);
            let p = b.declare_var(ptr_ty);
            let n = b.declare_var(types::I64);
            b.def_var(p, p0);
            b.def_var(n, n0);
            let (head, body, done) = (b.create_block(), b.create_block(), b.create_block());
            b.ins().jump(head, &[]);

            b.switch_to_block(head);
            let nv = b.use_var(n);
            let more = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, nv, 0);
            b.ins().brif(more, body, &[], done, &[]);

            b.switch_to_block(body);
            let nv = b.use_var(n);
            let pv = b.use_var(p);
            // Bound each request to 1 GiB so it fits the 32-bit count of `_write`.
            let cap = b.ins().iconst(types::I64, 1 << 30);
            let small = b.ins().icmp(IntCC::SignedLessThan, nv, cap);
            let chunk = b.ins().select(small, nv, cap);
            let wref = obj.declare_func_in_func(write, b.func);
            let written = if is_windows() {
                let c32 = b.ins().ireduce(types::I32, chunk);
                let call = b.ins().call(wref, &[fd, pv, c32]);
                let r = b.inst_results(call)[0];
                b.ins().sextend(types::I64, r)
            } else {
                let call = b.ins().call(wref, &[fd, pv, chunk]);
                b.inst_results(call)[0]
            };
            let failed = b.ins().icmp_imm_s(IntCC::SignedLessThanOrEqual, written, 0);
            let cont = b.create_block();
            b.ins().brif(failed, done, &[], cont, &[]);

            b.switch_to_block(cont);
            let np = b.ins().iadd(pv, written);
            let nn = b.ins().isub(nv, written);
            b.def_var(p, np);
            b.def_var(n, nn);
            b.ins().jump(head, &[]);

            b.switch_to_block(done);
            b.ins().return_(&[]);
            Ok(())
        })
    }

    /// `print_int(v, signed)`: decimal digits of `v` (two's complement if
    /// `signed`, otherwise unsigned) followed by `\n`, in one write.
    fn define_print_int(&self, obj: &mut ObjectModule) -> Result<(), CodegenError> {
        let write_all = self.write_all;
        Self::build(obj, self.print_int, |obj, b| {
            let ptr_ty = obj.target_config().pointer_type();
            let entry = b.current_block().expect("in entry");
            let params = b.block_params(entry).to_vec();
            let (v, signed) = (params[0], params[1]);
            const BUF: i64 = 32;
            let slot =
                b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, BUF as u32, 0));
            let base = b.ins().stack_addr(ptr_ty, slot, 0);
            let negative = b.ins().icmp_imm_s(IntCC::SignedLessThan, v, 0);
            let is_signed = b.ins().icmp_imm_s(IntCC::NotEqual, signed, 0);
            let neg = b.ins().band(negative, is_signed);
            // Negating i64::MIN wraps to itself, whose unsigned value is 2^63.
            let negated = b.ins().ineg(v);
            let mag0 = b.ins().select(neg, negated, v);
            let nl = b.ins().iconst(types::I8, i64::from(b'\n'));
            b.ins().store(MemFlagsData::trusted(), nl, base, (BUF - 1) as i32);

            let pos = b.declare_var(types::I64);
            let mag = b.declare_var(types::I64);
            let start = b.ins().iconst(types::I64, BUF - 1);
            b.def_var(pos, start);
            b.def_var(mag, mag0);
            let (digit, after, minus, out) = (
                b.create_block(),
                b.create_block(),
                b.create_block(),
                b.create_block(),
            );
            b.ins().jump(digit, &[]);

            b.switch_to_block(digit);
            let p = b.use_var(pos);
            let p = b.ins().iadd_imm_s(p, -1);
            b.def_var(pos, p);
            let mv = b.use_var(mag);
            let d = b.ins().urem_imm_u(mv, 10);
            let d8 = b.ins().ireduce(types::I8, d);
            let ch = b.ins().iadd_imm_s(d8, i64::from(b'0'));
            let off = emit::to_ptr(b, ptr_ty, p);
            let addr = b.ins().iadd(base, off);
            b.ins().store(MemFlagsData::trusted(), ch, addr, 0);
            let q = b.ins().udiv_imm_u(mv, 10);
            b.def_var(mag, q);
            b.ins().brif(q, digit, &[], after, &[]);

            b.switch_to_block(after);
            b.ins().brif(neg, minus, &[], out, &[]);

            b.switch_to_block(minus);
            let p = b.use_var(pos);
            let p = b.ins().iadd_imm_s(p, -1);
            b.def_var(pos, p);
            let dash = b.ins().iconst(types::I8, i64::from(b'-'));
            let off = emit::to_ptr(b, ptr_ty, p);
            let addr = b.ins().iadd(base, off);
            b.ins().store(MemFlagsData::trusted(), dash, addr, 0);
            b.ins().jump(out, &[]);

            b.switch_to_block(out);
            let p = b.use_var(pos);
            let off = emit::to_ptr(b, ptr_ty, p);
            let addr = b.ins().iadd(base, off);
            let total = b.ins().iconst(types::I64, BUF);
            let len = b.ins().isub(total, p);
            let one = b.ins().iconst(types::I32, 1);
            let f = obj.declare_func_in_func(write_all, b.func);
            b.ins().call(f, &[one, addr, len]);
            b.ins().return_(&[]);
            Ok(())
        })
    }

    fn define_print_bool(&self, obj: &mut ObjectModule) -> Result<(), CodegenError> {
        let (write_all, t, f) = (self.write_all, self.true_text, self.false_text);
        Self::build(obj, self.print_bool, |obj, b| {
            let ptr_ty = obj.target_config().pointer_type();
            let entry = b.current_block().expect("in entry");
            let v = b.block_params(entry)[0];
            let tg = obj.declare_data_in_func(t, b.func);
            let fg = obj.declare_data_in_func(f, b.func);
            let tp = b.ins().symbol_value(ptr_ty, tg);
            let fp = b.ins().symbol_value(ptr_ty, fg);
            let p = b.ins().select(v, tp, fp);
            let five = b.ins().iconst(types::I64, 5);
            let six = b.ins().iconst(types::I64, 6);
            let len = b.ins().select(v, five, six);
            let one = b.ins().iconst(types::I32, 1);
            let wf = obj.declare_func_in_func(write_all, b.func);
            b.ins().call(wf, &[one, p, len]);
            b.ins().return_(&[]);
            Ok(())
        })
    }

    fn define_trap(&self, obj: &mut ObjectModule, id: FuncId, msg: DataId) -> Result<(), CodegenError> {
        let (write_all, exit) = (self.write_all, self.exit);
        let len = TrapKind::ALL
            .iter()
            .zip(&self.trap_messages)
            .find(|(_, d)| **d == msg)
            .map(|(k, _)| k.message().len())
            .expect("message belongs to a trap kind");
        Self::build(obj, id, |obj, b| {
            let ptr_ty = obj.target_config().pointer_type();
            let g = obj.declare_data_in_func(msg, b.func);
            let p = b.ins().symbol_value(ptr_ty, g);
            let n = b.ins().iconst(types::I64, len as i64);
            let two = b.ins().iconst(types::I32, 2);
            let wf = obj.declare_func_in_func(write_all, b.func);
            b.ins().call(wf, &[two, p, n]);
            let code = b.ins().iconst(types::I32, i64::from(TRAP_EXIT_STATUS));
            let ef = obj.declare_func_in_func(exit, b.func);
            b.ins().call(ef, &[code]);
            b.ins().trap(unreachable_code());
            Ok(())
        })
    }

    /// C `main`: puts stdout and stderr in binary mode on Windows so `\n` is
    /// not translated, records the stack budget, calls the program's `main`
    /// (after the same stack check as any call), and returns its status.
    fn define_entry(
        &self,
        obj: &mut ObjectModule,
        m: &tamp_ir::Module,
        funcs: &[FuncId],
        frames: &[u64],
    ) -> Result<(), CodegenError> {
        let main = m.main.expect("codegen requires a main function");
        let user_main = funcs[main.0 as usize];
        let main_frame = frames[main.0 as usize];
        let returns_status = m.funcs[main.0 as usize].ret.is_some();
        let setmode = self.setmode;
        let overflow = self.trap_fn(TrapKind::StackOverflow);
        Self::build(obj, self.entry, |obj, b| {
            let ptr_ty = obj.target_config().pointer_type();
            let sp = b.ins().get_stack_pointer(ptr_ty);
            let limit = b.ins().iadd_imm_s(sp, -STACK_BUDGET);
            let g = obj.declare_data_in_func(self.stack_limit, b.func);
            let addr = b.ins().symbol_value(ptr_ty, g);
            b.ins().store(MemFlagsData::trusted(), limit, addr, 0);
            if let Some(sm) = setmode {
                let f = obj.declare_func_in_func(sm, b.func);
                // _O_BINARY
                let binary = b.ins().iconst(types::I32, 0x8000);
                for fd in [1, 2] {
                    let fd = b.ins().iconst(types::I32, fd);
                    b.ins().call(f, &[fd, binary]);
                }
            }
            let over = emit::stack_exhausted(b, obj, self, main_frame);
            let trap = b.create_block();
            let run = b.create_block();
            b.ins().brif(over, trap, &[], run, &[]);
            b.switch_to_block(trap);
            b.set_cold_block(trap);
            let tf = obj.declare_func_in_func(overflow, b.func);
            b.ins().call(tf, &[]);
            b.ins().trap(unreachable_code());
            b.switch_to_block(run);
            let f = obj.declare_func_in_func(user_main, b.func);
            let call = b.ins().call(f, &[]);
            let status = if returns_status {
                b.inst_results(call)[0]
            } else {
                b.ins().iconst(types::I32, 0)
            };
            b.ins().return_(&[status]);
            Ok(())
        })
    }
}
