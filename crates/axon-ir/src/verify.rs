//! IR verifier. Checks the structural and typing invariants listed in
//! docs/architecture/ir.md. Lowering output is verified before code
//! generation; a failure is a compiler bug.

use crate::ir::*;

/// Verifies every function of `m`. Returns one message per violation.
pub fn verify_module(m: &Module) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    for (i, f) in m.funcs.iter().enumerate() {
        verify_function(m, f, &mut |msg| errs.push(format!("fn {} (#{i}): {msg}", f.name)));
    }
    if let Some(main) = m.main {
        match m.funcs.get(main.0 as usize) {
            None => errs.push("main refers to a missing function".into()),
            Some(f) => {
                if f.param_count != 0 || !matches!(f.ret, None | Some(Type::I32)) {
                    errs.push("main must have signature () or () -> i32".into());
                }
            }
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

fn verify_function(m: &Module, f: &Function, err: &mut dyn FnMut(String)) {
    if f.blocks.is_empty() {
        err("function has no blocks".into());
        return;
    }
    if f.param_count as usize > f.locals.len() {
        err("more parameters than locals".into());
        return;
    }
    let nb = f.blocks.len() as u32;
    let nt = f.temps.len();
    let mut defined_anywhere = vec![false; nt];

    for (bi, block) in f.blocks.iter().enumerate() {
        let mut live = vec![false; nt];
        let mut at = |msg: String| err(format!("b{bi}: {msg}"));

        let temp_ok = |t: Temp, live: &[bool], at: &mut dyn FnMut(String)| -> Option<Type> {
            match live.get(t.0 as usize) {
                None => {
                    at(format!("t{} does not exist", t.0));
                    None
                }
                Some(false) => {
                    at(format!("t{} used before its definition in this block", t.0));
                    None
                }
                Some(true) => Some(f.temps[t.0 as usize]),
            }
        };
        let local_ty = |l: Local, at: &mut dyn FnMut(String)| -> Option<LocalType> {
            let r = f.locals.get(l.0 as usize).copied();
            if r.is_none() {
                at(format!("l{} does not exist", l.0));
            }
            r
        };

        for inst in &block.insts {
            let uses: Vec<Option<Type>> = inst.uses().iter().map(|&t| temp_ok(t, &live, &mut at)).collect();
            let dst_ty = inst.def().and_then(|d| f.temps.get(d.0 as usize).copied());
            if let Some(d) = inst.def() {
                if d.0 as usize >= nt {
                    at(format!("t{} does not exist", d.0));
                    continue;
                }
                if std::mem::replace(&mut defined_anywhere[d.0 as usize], true) {
                    at(format!("t{} is defined more than once", d.0));
                }
            }
            if uses.iter().any(|u| u.is_none()) {
                if let Some(d) = inst.def() {
                    live[d.0 as usize] = true;
                }
                continue;
            }
            let u: Vec<Type> = uses.into_iter().map(|x| x.expect("checked above")).collect();
            match inst {
                Inst::Const { value, .. } => {
                    if Some(value.ty()) != dst_ty {
                        at("constant type differs from destination".into());
                    }
                    if let Const::Int(t, v) = value {
                        let (lo, hi) = t.int_range();
                        if !t.is_int() || *v < lo || *v > hi {
                            at(format!("integer constant {v} is not a valid {t}"));
                        }
                    }
                }
                Inst::Unary { op, .. } => {
                    let t = u[0];
                    let ok = match op {
                        UnOp::Neg => (t.is_int() && t.is_signed()) || t.is_float(),
                        UnOp::Not => t.is_int() || t == Type::Bool,
                    };
                    if !ok || dst_ty != Some(t) {
                        at(format!("invalid unary {op:?} on {t}"));
                    }
                }
                Inst::Binary { op, .. } => {
                    let (a, b) = (u[0], u[1]);
                    let ok = a == b
                        && dst_ty == Some(a)
                        && match op {
                            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => a.is_int() || a.is_float(),
                            _ => a.is_int(),
                        };
                    if !ok {
                        at(format!("invalid binary {} on {a}, {b}", op.name()));
                    }
                }
                Inst::Cmp { op, .. } => {
                    let (a, b) = (u[0], u[1]);
                    let ok = a == b
                        && dst_ty == Some(Type::Bool)
                        && (matches!(op, CmpOp::Eq | CmpOp::Ne) || a != Type::Bool);
                    if !ok {
                        at(format!("invalid comparison {} on {a}, {b}", op.name()));
                    }
                }
                Inst::Convert { .. } => {
                    let numeric = |t: Type| t.is_int() || t.is_float();
                    if !(numeric(u[0]) && dst_ty.is_some_and(numeric)) {
                        at("conversion between non-numeric types".into());
                    }
                }
                Inst::Load { local, .. } => {
                    if let Some(lt) = local_ty(*local, &mut at)
                        && Some(lt) != dst_ty.map(LocalType::Scalar)
                    {
                        at(format!("load of l{} has the wrong type", local.0));
                    }
                }
                Inst::Store { local, .. } => {
                    if let Some(lt) = local_ty(*local, &mut at) {
                        if lt != LocalType::Scalar(u[0]) {
                            at(format!("store to l{} has the wrong type", local.0));
                        }
                        if (local.0) < f.param_count {
                            at(format!("store to parameter l{}", local.0));
                        }
                    }
                }
                Inst::LoadElem { array, .. } | Inst::StoreElem { array, .. } => {
                    let elem = match local_ty(*array, &mut at) {
                        Some(LocalType::Array(e, _)) => Some(e),
                        Some(_) => {
                            at(format!("l{} is not an array", array.0));
                            None
                        }
                        None => None,
                    };
                    if !u[0].is_int() {
                        at("array index is not an integer".into());
                    }
                    if let Some(e) = elem {
                        let got = match inst {
                            Inst::LoadElem { .. } => dst_ty,
                            _ => Some(u[1]),
                        };
                        if got != Some(e) {
                            at(format!("element type of l{} is {e}", array.0));
                        }
                    }
                    if matches!(inst, Inst::StoreElem { .. }) && array.0 < f.param_count {
                        at(format!("store into parameter l{}", array.0));
                    }
                }
                Inst::CopyArray { dst, src } => {
                    let (d, s) = (local_ty(*dst, &mut at), local_ty(*src, &mut at));
                    if d.is_some() && (d != s || !matches!(d, Some(LocalType::Array(..)))) {
                        at("copy between different or non-array locals".into());
                    }
                    if dst.0 < f.param_count {
                        at(format!("copy into parameter l{}", dst.0));
                    }
                }
                Inst::FillArray { array, .. } => match local_ty(*array, &mut at) {
                    Some(LocalType::Array(e, _)) if e == u[0] => {}
                    Some(_) => at(format!("fill of l{} has the wrong type", array.0)),
                    None => {}
                },
                Inst::Call { dst, func, args } => {
                    let Some(callee) = m.funcs.get(func.0 as usize) else {
                        at(format!("call to missing function #{}", func.0));
                        continue;
                    };
                    if args.len() != callee.param_count as usize {
                        at(format!("call to {} with {} arguments", callee.name, args.len()));
                        continue;
                    }
                    let mut ti = 0;
                    for (k, a) in args.iter().enumerate() {
                        let want = callee.locals[k];
                        let got = match a {
                            Arg::Temp(_) => {
                                ti += 1;
                                Some(LocalType::Scalar(u[ti - 1]))
                            }
                            Arg::Array(l) => local_ty(*l, &mut at),
                        };
                        if got.is_some() && got != Some(want) {
                            at(format!(
                                "argument {k} of call to {} has the wrong type",
                                callee.name
                            ));
                        }
                    }
                    if dst.map(|d| f.temps[d.0 as usize]) != callee.ret {
                        at(format!("result of call to {} has the wrong type", callee.name));
                    }
                }
                Inst::Print { .. } => {
                    if u[0].is_float() {
                        at("print of a float".into());
                    }
                }
            }
            if let Some(d) = inst.def() {
                live[d.0 as usize] = true;
            }
        }

        let target_ok = |b: BlockId, at: &mut dyn FnMut(String)| {
            if b.0 >= nb {
                at(format!("branch to missing block b{}", b.0));
            }
        };
        match &block.term {
            Terminator::Jump(t) => target_ok(*t, &mut at),
            Terminator::Branch { cond, then, els } => {
                if let Some(t) = temp_ok(*cond, &live, &mut at)
                    && t != Type::Bool
                {
                    at("branch condition is not bool".into());
                }
                target_ok(*then, &mut at);
                target_ok(*els, &mut at);
            }
            Terminator::Return(v) => {
                let got = v.and_then(|t| temp_ok(t, &live, &mut at));
                if v.is_some() && got.is_none() {
                    continue;
                }
                if got != f.ret {
                    at("return type differs from the signature".into());
                }
            }
            Terminator::Unreachable => {}
        }
    }
}
