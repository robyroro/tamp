//! Deterministic text form of the IR, used by `tamp emit-ir` and in tests.
//! The format is for inspection; it is not yet parsed back.

use crate::ir::*;
use std::fmt::Write as _;

pub fn print_module(m: &Module) -> String {
    let mut out = String::new();
    for (i, f) in m.funcs.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        print_function(m, f, &mut out);
    }
    out
}

fn print_function(m: &Module, f: &Function, out: &mut String) {
    let _ = write!(out, "fn {}(", f.name);
    for (i, l) in f.locals.iter().enumerate().take(f.param_count as usize) {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "l{i}:{l}");
    }
    out.push(')');
    if let Some(r) = f.ret {
        let _ = write!(out, " -> {r}");
    }
    out.push_str(" {\n");
    if f.locals.len() > f.param_count as usize {
        out.push_str("  locals");
        for (i, l) in f.locals.iter().enumerate().skip(f.param_count as usize) {
            let _ = write!(out, " l{i}:{l}");
        }
        out.push('\n');
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(out, "b{bi}:");
        for inst in &b.insts {
            out.push_str("  ");
            print_inst(m, f, inst, out);
            out.push('\n');
        }
        out.push_str("  ");
        match &b.term {
            Terminator::Jump(t) => {
                let _ = write!(out, "jump b{}", t.0);
            }
            Terminator::Branch { cond, then, els } => {
                let _ = write!(out, "br t{} b{} b{}", cond.0, then.0, els.0);
            }
            Terminator::Return(Some(t)) => {
                let _ = write!(out, "ret t{}", t.0);
            }
            Terminator::Return(None) => out.push_str("ret"),
            Terminator::Unreachable => out.push_str("unreachable"),
        }
        out.push('\n');
    }
    out.push_str("}\n");
}

fn print_inst(m: &Module, f: &Function, inst: &Inst, out: &mut String) {
    let ty = |t: Temp| f.temp_type(t);
    match inst {
        Inst::Const { dst, value } => {
            let v = match value {
                Const::Int(_, v) => v.to_string(),
                Const::F32(x) => format!("{x:?}"),
                Const::F64(x) => format!("{x:?}"),
                Const::Bool(b) => b.to_string(),
            };
            let _ = write!(out, "t{} = const.{} {v}", dst.0, value.ty());
        }
        Inst::Unary { dst, op, a } => {
            let name = match op {
                UnOp::Neg => "neg",
                UnOp::Not => "not",
            };
            let _ = write!(out, "t{} = {name}.{} t{}", dst.0, ty(*dst), a.0);
        }
        Inst::Binary { dst, op, a, b } => {
            let _ = write!(out, "t{} = {}.{} t{} t{}", dst.0, op.name(), ty(*dst), a.0, b.0);
        }
        Inst::Cmp { dst, op, a, b } => {
            let _ = write!(out, "t{} = cmp.{}.{} t{} t{}", dst.0, op.name(), ty(*a), a.0, b.0);
        }
        Inst::Convert { dst, a, proven } => {
            let p = if *proven { ".proven" } else { "" };
            let _ = write!(out, "t{} = convert{p}.{}.{} t{}", dst.0, ty(*a), ty(*dst), a.0);
        }
        Inst::Load { dst, local } => {
            let _ = write!(out, "t{} = load l{}", dst.0, local.0);
        }
        Inst::Store { local, value } => {
            let _ = write!(out, "store l{} t{}", local.0, value.0);
        }
        Inst::LoadElem {
            dst,
            array,
            index,
            proven,
        } => {
            let p = if *proven { ".proven" } else { "" };
            let _ = write!(out, "t{} = load.elem{p} l{} t{}", dst.0, array.0, index.0);
        }
        Inst::StoreElem {
            array,
            index,
            value,
            proven,
        } => {
            let p = if *proven { ".proven" } else { "" };
            let _ = write!(out, "store.elem{p} l{} t{} t{}", array.0, index.0, value.0);
        }
        Inst::CopyArray { dst, src } => {
            let _ = write!(out, "copy l{} l{}", dst.0, src.0);
        }
        Inst::FillArray { array, value } => {
            let _ = write!(out, "fill l{} t{}", array.0, value.0);
        }
        Inst::Call { dst, func, args } => {
            if let Some(d) = dst {
                let _ = write!(out, "t{} = ", d.0);
            }
            let _ = write!(out, "call {}(", m.funcs[func.0 as usize].name);
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = match a {
                    Arg::Temp(t) => write!(out, "t{}", t.0),
                    Arg::Array(l) => write!(out, "l{}", l.0),
                };
            }
            out.push(')');
        }
        Inst::Print { value } => {
            let _ = write!(out, "print.{} t{}", ty(*value), value.0);
        }
    }
}
