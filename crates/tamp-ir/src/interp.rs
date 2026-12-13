//! Reference interpreter for verified IR.
//!
//! The interpreter defines the observable behaviour that native code must
//! reproduce: stdout bytes, exit status and trap kind. It runs in-process
//! with an instruction budget, a call-depth limit and a memory budget, and
//! uses an explicit frame stack, so untrusted programs cannot exhaust the
//! host stack or allocate without bound. It performs no I/O other than
//! writing to the supplied output. Locals start zeroed.

use crate::ir::*;
use std::io::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Int(i128),
    F32(f32),
    F64(f64),
    Bool(bool),
}

impl Value {
    fn int(self) -> i128 {
        match self {
            Value::Int(v) => v,
            other => panic!("expected integer, found {other:?}"),
        }
    }

    fn bool(self) -> bool {
        match self {
            Value::Bool(b) => b,
            other => panic!("expected bool, found {other:?}"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Maximum number of instructions and terminators executed.
    pub fuel: u64,
    /// Maximum number of simultaneously active calls, including `main`.
    pub max_call_depth: usize,
    /// Maximum host memory, in bytes, used by all active frames together
    /// (locals, array contents and temporaries as the interpreter stores
    /// them, which is larger than their native size).
    pub max_memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            fuel: 10_000_000_000,
            max_call_depth: 100_000,
            max_memory: 512 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Normal termination with this exit status.
    Exit(i32),
    Trap(TrapKind),
}

#[derive(Debug)]
pub enum InterpError {
    NoMain,
    FuelExhausted,
    CallDepthExceeded,
    MemoryLimitExceeded,
    /// An operation whose check range analysis proved cannot fail failed
    /// it: a compiler bug, reported instead of a trap.
    ProofViolated {
        func: String,
        op: &'static str,
    },
    Output(std::io::Error),
}

#[derive(Clone, Debug)]
enum Slot {
    Scalar(Option<Value>),
    Array(Vec<Value>),
}

struct Frame {
    func: usize,
    block: usize,
    ip: usize,
    locals: Vec<Slot>,
    temps: Vec<Option<Value>>,
    /// Temporary in the caller that receives the return value.
    ret_to: Option<Temp>,
    /// Host bytes charged against [`Limits::max_memory`].
    bytes: usize,
}

fn zero(t: Type) -> Value {
    match t {
        Type::F32 => Value::F32(0.0),
        Type::F64 => Value::F64(0.0),
        Type::Bool => Value::Bool(false),
        _ => Value::Int(0),
    }
}

/// Host bytes a frame for `f` occupies, computed before allocating it.
fn frame_bytes(f: &Function) -> usize {
    use std::mem::size_of;
    let elems: usize = f
        .locals
        .iter()
        .map(|l| match l {
            LocalType::Scalar(_) => 0,
            LocalType::Array(_, n) => *n as usize,
        })
        .sum();
    size_of::<Frame>()
        + f.locals.len() * size_of::<Slot>()
        + elems * size_of::<Value>()
        + f.temps.len() * size_of::<Option<Value>>()
}

fn new_frame(f: &Function, func: usize, ret_to: Option<Temp>, bytes: usize) -> Frame {
    let locals = f
        .locals
        .iter()
        .map(|l| match l {
            LocalType::Scalar(t) => Slot::Scalar(Some(zero(*t))),
            LocalType::Array(t, n) => Slot::Array(vec![zero(*t); *n as usize]),
        })
        .collect();
    Frame {
        func,
        block: 0,
        ip: 0,
        locals,
        temps: vec![None; f.temps.len()],
        ret_to,
        bytes,
    }
}

/// Runs `main` of a verified module, writing program output to `out`.
pub fn run(m: &Module, limits: Limits, out: &mut dyn Write) -> Result<Outcome, InterpError> {
    let main = m.main.ok_or(InterpError::NoMain)?;
    let mut fuel = limits.fuel;
    let main_fn = &m.funcs[main.0 as usize];
    let mut memory = frame_bytes(main_fn);
    if memory > limits.max_memory {
        return Err(InterpError::MemoryLimitExceeded);
    }
    let mut stack = vec![new_frame(main_fn, main.0 as usize, None, memory)];

    loop {
        if fuel == 0 {
            return Err(InterpError::FuelExhausted);
        }
        fuel -= 1;
        let depth = stack.len();
        let fr = stack.last_mut().expect("stack is non-empty while running");
        let f = &m.funcs[fr.func];
        let block = &f.blocks[fr.block];

        if fr.ip == block.insts.len() {
            match &block.term {
                Terminator::Jump(t) => {
                    fr.block = t.0 as usize;
                    fr.ip = 0;
                }
                Terminator::Branch { cond, then, els } => {
                    let c = fr.temps[cond.0 as usize].expect("verified").bool();
                    fr.block = if c { then.0 } else { els.0 } as usize;
                    fr.ip = 0;
                }
                Terminator::Return(v) => {
                    let value = v.map(|t| fr.temps[t.0 as usize].expect("verified"));
                    let ret_to = fr.ret_to;
                    memory -= fr.bytes;
                    stack.pop();
                    match stack.last_mut() {
                        Some(caller) => {
                            if let (Some(d), Some(v)) = (ret_to, value) {
                                caller.temps[d.0 as usize] = Some(v);
                            }
                        }
                        None => {
                            let code = value.map_or(0, |v| v.int() as i32);
                            return Ok(Outcome::Exit(code));
                        }
                    }
                }
                Terminator::Unreachable => {
                    panic!("reached `unreachable` in {}: compiler bug", f.name)
                }
            }
            continue;
        }

        let inst = &block.insts[fr.ip];
        fr.ip += 1;
        let get = |fr: &Frame, t: Temp| fr.temps[t.0 as usize].expect("verified: defined before use");
        let result: Result<Option<Value>, TrapKind> = match inst {
            Inst::Const { value, .. } => Ok(Some(match *value {
                Const::Int(_, v) => Value::Int(v),
                Const::F32(x) => Value::F32(x),
                Const::F64(x) => Value::F64(x),
                Const::Bool(b) => Value::Bool(b),
            })),
            Inst::Unary { dst, op, a } => unary(*op, f.temp_type(*dst), get(fr, *a)).map(Some),
            Inst::Binary { dst, op, a, b } => {
                binary(*op, f.temp_type(*dst), get(fr, *a), get(fr, *b)).map(Some)
            }
            Inst::Cmp { op, a, b, .. } => Ok(Some(Value::Bool(compare(*op, get(fr, *a), get(fr, *b))))),
            Inst::Convert { dst, a, .. } => {
                convert(get(fr, *a), f.temp_type(*a), f.temp_type(*dst)).map(Some)
            }
            Inst::Load { local, .. } => match &fr.locals[local.0 as usize] {
                Slot::Scalar(v) => Ok(Some(v.expect("scalar locals always hold a value"))),
                Slot::Array(_) => unreachable!("verified: scalar load"),
            },
            Inst::Store { local, value } => {
                let v = get(fr, *value);
                fr.locals[local.0 as usize] = Slot::Scalar(Some(v));
                Ok(None)
            }
            Inst::LoadElem { array, index, .. } => {
                let i = get(fr, *index).int();
                match &fr.locals[array.0 as usize] {
                    Slot::Array(xs) => match usize::try_from(i).ok().and_then(|i| xs.get(i)) {
                        Some(v) => Ok(Some(*v)),
                        None => Err(TrapKind::IndexOutOfBounds),
                    },
                    Slot::Scalar(_) => unreachable!("verified: array local"),
                }
            }
            Inst::StoreElem {
                array, index, value, ..
            } => {
                let i = get(fr, *index).int();
                let v = get(fr, *value);
                match &mut fr.locals[array.0 as usize] {
                    Slot::Array(xs) => match usize::try_from(i).ok().and_then(|i| xs.get_mut(i)) {
                        Some(slot) => {
                            *slot = v;
                            Ok(None)
                        }
                        None => Err(TrapKind::IndexOutOfBounds),
                    },
                    Slot::Scalar(_) => unreachable!("verified: array local"),
                }
            }
            Inst::CopyArray { dst, src } => {
                let s = fr.locals[src.0 as usize].clone();
                fr.locals[dst.0 as usize] = s;
                Ok(None)
            }
            Inst::FillArray { array, value } => {
                let v = get(fr, *value);
                if let Slot::Array(xs) = &mut fr.locals[array.0 as usize] {
                    xs.iter_mut().for_each(|x| *x = v);
                }
                Ok(None)
            }
            Inst::Print { value } => {
                let line = match get(fr, *value) {
                    Value::Int(v) => format!("{v}\n"),
                    Value::Bool(b) => format!("{b}\n"),
                    Value::F32(x) => format!("{}\n", crate::float::format_f32(x)),
                    Value::F64(x) => format!("{}\n", crate::float::format_f64(x)),
                };
                out.write_all(line.as_bytes()).map_err(InterpError::Output)?;
                Ok(None)
            }
            Inst::Call { dst, func, args } => {
                if depth >= limits.max_call_depth {
                    return Err(InterpError::CallDepthExceeded);
                }
                let callee = &m.funcs[func.0 as usize];
                let bytes = frame_bytes(callee);
                if bytes > limits.max_memory - memory {
                    return Err(InterpError::MemoryLimitExceeded);
                }
                memory += bytes;
                let mut frame = new_frame(callee, func.0 as usize, *dst, bytes);
                for (k, a) in args.iter().enumerate() {
                    frame.locals[k] = match a {
                        Arg::Temp(t) => Slot::Scalar(Some(get(fr, *t))),
                        Arg::Array(l) => fr.locals[l.0 as usize].clone(),
                    };
                }
                stack.push(frame);
                continue;
            }
        };
        match result {
            Ok(Some(v)) => {
                let d = inst.def().expect("value-producing instruction defines a temp");
                fr.temps[d.0 as usize] = Some(v);
            }
            Ok(None) => {}
            Err(trap) => {
                if let Some(op) = proven_name(inst) {
                    return Err(InterpError::ProofViolated {
                        func: f.name.clone(),
                        op,
                    });
                }
                return Ok(Outcome::Trap(trap));
            }
        }
    }
}

/// Name of an instruction whose check range analysis removed (so it must
/// never fail), or `None` for a checked instruction.
fn proven_name(inst: &Inst) -> Option<&'static str> {
    match inst {
        Inst::Binary { op, .. } if matches!(op, BinOp::AddProven | BinOp::SubProven | BinOp::MulProven) => {
            Some(op.name())
        }
        Inst::Convert { proven: true, .. } => Some("convert.proven"),
        Inst::LoadElem { proven: true, .. } => Some("load.elem.proven"),
        Inst::StoreElem { proven: true, .. } => Some("store.elem.proven"),
        _ => None,
    }
}

fn unary(op: UnOp, ty: Type, a: Value) -> Result<Value, TrapKind> {
    Ok(match (op, a) {
        (UnOp::Neg, Value::Int(v)) => {
            let (lo, hi) = ty.int_range();
            let r = -v;
            if r < lo || r > hi {
                return Err(TrapKind::IntegerOverflow);
            }
            Value::Int(r)
        }
        (UnOp::Neg, Value::F32(x)) => Value::F32(-x),
        (UnOp::Neg, Value::F64(x)) => Value::F64(-x),
        (UnOp::Not, Value::Bool(b)) => Value::Bool(!b),
        (UnOp::Not, Value::Int(v)) => Value::Int(ty.wrap(!v)),
        (op, v) => unreachable!("verified: {op:?} on {v:?}"),
    })
}

fn checked(ty: Type, r: Option<i128>) -> Result<Value, TrapKind> {
    let (lo, hi) = ty.int_range();
    match r {
        Some(r) if lo <= r && r <= hi => Ok(Value::Int(r)),
        _ => Err(TrapKind::IntegerOverflow),
    }
}

fn binary(op: BinOp, ty: Type, a: Value, b: Value) -> Result<Value, TrapKind> {
    use BinOp::*;
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => {
            let bits = ty.bits() as i128;
            match op {
                Add | AddProven => checked(ty, x.checked_add(y)),
                Sub | SubProven => checked(ty, x.checked_sub(y)),
                Mul | MulProven => checked(ty, x.checked_mul(y)),
                Div | Rem => {
                    if y == 0 {
                        return Err(TrapKind::DivisionByZero);
                    }
                    let r = if op == Div { x / y } else { x % y };
                    // MIN / -1 overflows; MIN % -1 is defined to trap as well.
                    if ty.is_signed() && y == -1 && x == ty.int_range().0 {
                        return Err(TrapKind::IntegerOverflow);
                    }
                    Ok(Value::Int(r))
                }
                AddWrap => Ok(Value::Int(ty.wrap(x.wrapping_add(y)))),
                SubWrap => Ok(Value::Int(ty.wrap(x.wrapping_sub(y)))),
                MulWrap => Ok(Value::Int(ty.wrap(x.wrapping_mul(y)))),
                And => Ok(Value::Int(x & y)),
                Or => Ok(Value::Int(x | y)),
                Xor => Ok(Value::Int(x ^ y)),
                Shl | Shr => {
                    if y < 0 || y >= bits {
                        return Err(TrapKind::ShiftOutOfRange);
                    }
                    let r = if op == Shl {
                        ty.wrap(((x as u128) << y) as i128)
                    } else {
                        x >> y
                    };
                    Ok(Value::Int(r))
                }
            }
        }
        (Value::F32(x), Value::F32(y)) => Ok(Value::F32(match op {
            Add => x + y,
            Sub => x - y,
            Mul => x * y,
            Div => x / y,
            _ => unreachable!("verified: float {op:?}"),
        })),
        (Value::F64(x), Value::F64(y)) => Ok(Value::F64(match op {
            Add => x + y,
            Sub => x - y,
            Mul => x * y,
            Div => x / y,
            _ => unreachable!("verified: float {op:?}"),
        })),
        (a, b) => unreachable!("verified: {op:?} on {a:?}, {b:?}"),
    }
}

fn compare(op: CmpOp, a: Value, b: Value) -> bool {
    use CmpOp::*;
    fn cmp<T: PartialOrd>(op: CmpOp, x: T, y: T) -> bool {
        match op {
            Eq => x == y,
            Ne => x != y,
            Lt => x < y,
            Le => x <= y,
            Gt => x > y,
            Ge => x >= y,
        }
    }
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => cmp(op, x, y),
        (Value::F32(x), Value::F32(y)) => cmp(op, x, y),
        (Value::F64(x), Value::F64(y)) => cmp(op, x, y),
        (Value::Bool(x), Value::Bool(y)) => cmp(op, x, y),
        (a, b) => unreachable!("verified: compare {a:?}, {b:?}"),
    }
}

fn convert(a: Value, from: Type, to: Type) -> Result<Value, TrapKind> {
    if to.is_int() {
        let (lo, hi) = to.int_range();
        let v = match a {
            Value::Int(v) => v,
            Value::F32(_) | Value::F64(_) => {
                let x = match a {
                    Value::F32(x) => f64::from(x),
                    Value::F64(x) => x,
                    _ => unreachable!(),
                };
                let t = x.trunc();
                // Bounds are powers of two, exactly representable as f64:
                // accept lo <= t < hi + 1. NaN fails both comparisons.
                let lo_f = lo as f64;
                let hi_f = (hi + 1) as f64;
                if !(t >= lo_f && t < hi_f) {
                    return Err(TrapKind::ConversionOutOfRange);
                }
                t as i128
            }
            other => unreachable!("verified: convert {other:?}"),
        };
        if v < lo || v > hi {
            return Err(TrapKind::ConversionOutOfRange);
        }
        return Ok(Value::Int(v));
    }
    Ok(match (a, to) {
        (Value::Int(v), Type::F64) => Value::F64(if from.is_signed() {
            v as i64 as f64
        } else {
            v as u64 as f64
        }),
        (Value::Int(v), Type::F32) => Value::F32(if from.is_signed() {
            v as i64 as f32
        } else {
            v as u64 as f32
        }),
        (Value::F32(x), Type::F64) => Value::F64(f64::from(x)),
        (Value::F64(x), Type::F32) => Value::F32(x as f32),
        (Value::F32(x), Type::F32) => Value::F32(x),
        (Value::F64(x), Type::F64) => Value::F64(x),
        (a, t) => unreachable!("verified: convert {a:?} to {t}"),
    })
}
